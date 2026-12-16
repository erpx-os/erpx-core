# ERPX Local API installer (macOS)

`install-local-api.sh` installs one owned ERPX Local-mode server on a Mac:
a private PostgreSQL 18 cluster, a generated `private.json`, and a launchd
LaunchAgent for `erpx-server local-api`. It never touches the shared
development cluster, the development gateway, or staging. The server
applies the Control and HoldingWrite migrations itself at startup, connects
only to loopback PostgreSQL, and validates `private.json` with
`LocalApiConfiguration::parse` (mode `local`, transport
`direct-loopback`, exact `erpx_local_*` database URLs).

## Prerequisites

- macOS with PostgreSQL 18 tools on `PATH`: `pg_ctl`, `initdb`, `psql`,
  `createdb` (for example `brew install postgresql@18` and put its `bin`
  directory on `PATH`). The installer aborts when they are missing or are
  not version 18.
- `openssl` on `PATH`.
- A built `erpx-server` binary (default `/usr/local/bin/erpx-server`, or
  pass `--binary PATH`). The installer aborts when it is missing or not
  executable.

## Usage

Always preview first; `--dry-run` changes nothing and prints every planned
action plus the rendered plist between `PLIST_BEGIN`/`PLIST_END` markers:

```sh
ops/macos/install-local-api.sh --dry-run
ops/macos/install-local-api.sh --dry-run --lan-listen 192.168.1.50:3443 --lan-days 30

ops/macos/install-local-api.sh                 # install only, do not load
ops/macos/install-local-api.sh --load          # install and bootstrap the agent
ops/macos/install-local-api.sh --data-home "$HOME/Library/Application Support/ERPX Local" --listen 127.0.0.1:3320
```

Options: `--data-home PATH` (default
`$HOME/Library/Application Support/ERPX Local`), `--listen ADDR` (loopback
only, default `127.0.0.1:3320`), `--lan-listen IP:PORT` (private IPv4
only, opt-in LAN sharing), `--lan-days N` (sharing expiry; requires
`--lan-listen`), `--binary PATH`, `--load`, `--dry-run`, `--help`.

## What it creates

Under the data home (mode `0700`, enforced again by the server at startup):

- `pgdata/` — owned PostgreSQL cluster (`initdb`), listening on
  `127.0.0.1:5432` with its Unix socket in `pg-socket/` under the data
  home. Local socket authentication is `trust` because the socket
  directory sits inside the `0700` data home; TCP host authentication is
  `scram-sha-256`. Roles `erpx_local_control_app` and
  `erpx_local_holding_app` (`NOCREATEDB NOCREATEROLE`) own databases
  `erpx_local_control` and `erpx_local_holding`, so the server (which
  applies migrations at startup) owns the DDL in both.
- `secrets.env` (mode `0600`) — the two generated database passwords.
  Values are never printed by the installer.
- `private.json` (mode `0600`) — the Local document the server reads. It
  carries the same passwords in its database URLs; treat both files as
  secrets and never commit them.
- `.erpx-local-cluster` — ownership marker. If `127.0.0.1:5432` already
  accepts connections and this marker (or `pgdata/PG_VERSION`) is absent,
  the installer aborts instead of sharing a foreign cluster. Do not
  delete the marker from a live installation.
- `logs/` — `postgres.log`, `local-api.log`, `local-api.error.log`.
- `lan.crt` / `lan.key` (key mode `0600`) — only with `--lan-listen`; a
  self-signed certificate with SAN `IP:<lan ip>,DNS:local.erpx.local`.

- `~/Library/LaunchAgents/com.erpx.local-api.plist` — rendered from
  `com.erpx.local-api.plist` in this directory with the binary path,
  config path, log paths, working directory (the data home), and the
  invoking user/group substituted at install time. It is written but not
  loaded unless `--load` is given.

## Holding binding seed

The server refuses to assemble without an active `holding_bindings` row
`h001` / `local` / `HOLDING_H001_DB` / `HOLDING_H001_READ_DB` /
`HOLDING_H001_FILES` in the Control database. The installer inserts that
row (idempotent `ON CONFLICT DO NOTHING`, as the `postgres` superuser over
the owned cluster socket) once the table exists. On a fresh install the
table only appears after the server's first startup applies the Control
migrations, so the installer prints `DEFERRED` in that case: start the
server once, then re-run the installer to seed (with `--load` it polls
for the table and seeds in the same run).

## Lifecycle

```sh
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.erpx.local-api.plist
launchctl bootout gui/$(id -u)/com.erpx.local-api
pg_ctl -D "$HOME/Library/Application Support/ERPX Local/pgdata" stop
```

Known gap: the owned PostgreSQL is started with `pg_ctl` and is not
launchd-supervised (only the API agent is rendered). After a reboot,
start it again with `pg_ctl -D <data-home>/pgdata -l <data-home>/logs/postgres.log -w start`
before bootstrapping the agent. A future lane should add a supervised
PostgreSQL plist.

## LAN sharing

Off unless `--lan-listen` is given. The installer then writes
`lanSharing=true`, `lanListen`, `lanTlsCert`, `lanTlsKey`, and (with
`--lan-days`) `lanExpiresAt` into `private.json`, generates the
certificate pair above, and prints the certificate SHA-256 fingerprint
(DER digest, hex). Record that fingerprint and pin it on each joining
device; the server prints the same fingerprint at startup, so compare
the two before trusting the endpoint. After `lanExpiresAt` the server
refuses the LAN bind and denies LAN requests with a plain 404 while
loopback use is unaffected. PostgreSQL always stays on loopback; LAN
clients reach only the TLS listener. Omit `--lan-days` for no expiry
(the certificate still has its own validity window).

## Safety rules

- Refuses to run when `ERPX_DEV_WORKSPACE_KEY` is set (never inside a dev
  workspace) and when any data-home component contains `erpx_dev`,
  `erpx_stage`, or `erpx_test` (never under shared dev cluster paths).
- Loopback and LAN port validation mirror the server: reserved ports
  (`3000`, `3001`, `3100`, `3101`, `3103`, `5432`, `5433`, `5435`, `8080`,
  `3200`–`3299`, and `0`) are refused everywhere.
- Idempotent and non-destructive: re-running skips existing passwords,
  cluster data, roles, databases, certificates, and `private.json`
  (printed as `SKIPPED`), and never overwrites `secrets.env` or
  `private.json`. LAN/listen changes therefore need a new data home or a
  manual config edit. To remove an installation, boot out the agent,
  stop PostgreSQL with `pg_ctl`, and delete the data home manually.

## Troubleshooting

- `127.0.0.1:5432 already accepts connections ...` — another PostgreSQL
  owns the port and no ERPX Local marker exists. Stop that cluster or
  choose another `--data-home`; the installer will not share it.
- Server rejects the config with a permissions error — restore mode
  `0600` on `private.json` (and `secrets.env`, `lan.key`) and `0700` on
  the data home.
- Agent fails to start — check `<data-home>/logs/local-api.error.log` and
  `<data-home>/logs/postgres.log`; the database must be running before
  the agent applies migrations.
