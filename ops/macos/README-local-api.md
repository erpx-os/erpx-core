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
ops/macos/install-local-api.sh --verify        # read-only checks of an existing install
ops/macos/install-local-api.sh --verify --lan-listen 192.168.1.50:3443   # also compare LAN settings
ops/macos/install-local-api.sh --revoke-lan --dry-run   # preview a LAN revocation stamp; change nothing
ops/macos/install-local-api.sh --revoke-lan             # stamp lanRevokedAt in the existing private.json
ops/macos/install-local-api.sh --data-home "$HOME/Library/Application Support/ERPX Local" --listen 127.0.0.1:3320
```

`--dry-run` and `--verify` are read-only on any host OS (off macOS they
print `WARN` lines and change nothing); `--revoke-lan --dry-run` is
likewise read-only on any host OS. A real install or a real revocation
still requires macOS and still aborts inside a dev workspace. See
Verification and Revoking LAN sharing.

Options: `--data-home PATH` (default
`$HOME/Library/Application Support/ERPX Local`), `--listen ADDR` (loopback
only, default `127.0.0.1:3320`), `--lan-listen IP:PORT` (private IPv4
only, opt-in LAN sharing), `--lan-days N` (sharing expiry; requires
`--lan-listen`), `--binary PATH`, `--load`, `--dry-run`, `--verify`
(read-only; cannot be combined with `--load` or `--dry-run`),
`--revoke-lan` (stamp `lanRevokedAt` in an existing owned config;
compatible only with `--data-home` and `--dry-run` — see Revoking LAN
sharing), `--help`. Each option may be given at most once.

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
- `client.json` (mode `0600`) — the native client's configuration
  (`version` 1, `baseUrl` `http://<listen>`, `holdingSlug` `local`). It
  carries no secrets and is never overwritten on re-run.
- `.erpx-local-cluster` — ownership marker; it is the only ownership
  proof. If `127.0.0.1:5432` already accepts connections and this marker
  is absent, the installer aborts instead of sharing a foreign cluster.
  Existing cluster data (`pgdata/PG_VERSION`) without this marker is
  likewise refused before anything is changed: `PG_VERSION` alone is
  not ownership, so an unrelated existing cluster is never adopted or
  mutated. Do not delete the marker from a live installation.
- `logs/` — `postgres.log`, `local-api.log`, `local-api.error.log`.
- `lan.crt` / `lan.key` (key mode `0600`) — only with `--lan-listen`; a
  self-signed certificate with SAN
  `IP:<lan ip>,DNS:local.erpx.local,DNS:account.erpx.local`.

- `~/Library/LaunchAgents/com.erpx.local-api.plist` — rendered from
  `com.erpx.local-api.plist` in this directory with the binary path,
  config path, log paths, working directory (the data home), and the
  invoking user/group substituted at install time. It is linted before
  it is written (`plutil` when present, else python3 plistlib; a parse
  failure aborts the install) and published by rename from a temporary
  file in the same directory. It is written but not loaded unless
  `--load` is given.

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

Jobs worker (manual loop): the installer creates the jobs roles and
`databases-jobs.json` in the data home by default (`--jobs-roles`), and
grants them after the first server start. Running the worker stays
manual:

```sh
erpx-server jobs --loop --database-manifest "<data-home>/databases-jobs.json"
```

Run that loop with the same scanner/preview environment the plist
carries (the `--scanner-env` / `--preview-env` values given at install,
e.g. `ERPX_CLAMAV_VERSION`, `ERPX_CLAMD_SOCKET`,
`ERPX_CLAMAV_DATABASE_DIR`, `ERPX_FILES_PREVIEW_BIN`). The worker writes
its heartbeat's `attachments.ready` from its own environment probes, and
health gates `jobs.ready` on heartbeat freshness and that flag together,
so a loop launched without the plist environment heartbeats on schedule
yet `/api/health` stays degraded. Without a running loop the heartbeat
ages out and health decays to degraded the same way.

## Native client

Launch the native app against this installation with the client config
the installer wrote:

```sh
ERPX_CLIENT_CONFIG="$HOME/Library/Application Support/ERPX Local/client.json" erpx-launcher
```

When `ERPX_CLIENT_CONFIG` is unset, the launcher discovers
`client.json` at that default data-home path itself (only a regular,
non-symlink, mode-`0600` file qualifies; the client's own strict
reader re-validates it). An explicit `ERPX_CLIENT_CONFIG` always wins,
and explicit `ERPX_INBOX_BASE_URL` / `ERPX_HOLDING_SLUG` environment
values still override the file per field. Installations made with a
non-default `--data-home` need the explicit environment pointer.

## Verification

Dry-run is the reproducible preview on any host (including a Linux
container): it prints every planned action, renders the plist
between `PLIST_BEGIN`/`PLIST_END`, lints the rendered plist when
python3 is available, and creates or modifies nothing. Off macOS, or with PostgreSQL tools or the server
binary missing, it prints `DRY-RUN: WARN` lines but still exits 0 —
treat any `DRY-RUN: WARN` as a failed verification on a provisioned
Mac. Two consecutive runs differ only in `lanExpiresAt` (derived from
the current time with `--lan-days`); normalize it before diffing:

```sh
ops/macos/install-local-api.sh --dry-run --lan-listen 192.168.1.50:3443 --lan-days 30 > /tmp/run1.txt
ops/macos/install-local-api.sh --dry-run --lan-listen 192.168.1.50:3443 --lan-days 30 > /tmp/run2.txt
sed 's/lanExpiresAt=[0-9]*/lanExpiresAt=N/' /tmp/run1.txt > /tmp/run1n.txt
sed 's/lanExpiresAt=[0-9]*/lanExpiresAt=N/' /tmp/run2.txt > /tmp/run2n.txt
diff /tmp/run1n.txt /tmp/run2n.txt   # expect no output
grep -c '^DRY-RUN: WARN' /tmp/run1.txt   # expect 0 on a provisioned Mac
```

`--verify` checks an existing install without changing anything and
without printing secret values (passwords are shape-checked only):

```sh
ops/macos/install-local-api.sh --verify
ops/macos/install-local-api.sh --verify --listen 127.0.0.1:3320 --lan-listen 192.168.1.50:3443
```

It prints one `OK:`/`FAIL:`/`WARN:` line per check and exits 1 if any
check failed: data-home existence, symlink state and mode `0700`;
unrelated top-level entries; cluster marker and `PG_VERSION`;
`secrets.env` presence, mode `0600`, and both passwords being 64 hex
chars; `private.json` presence, mode `0600`, `listen` and `dataHome`
matching the requested values, and both database URLs targeting the
owned loopback databases; `client.json` presence, mode `0600`,
version `1`, `baseUrl` matching the config listen, and `holdingSlug`
`local`; LAN sharing consistency (config fields
versus `--lan-listen`, cert/key paths, cert/key public-key match, and
the recomputed SHA-256 fingerprint); the LaunchAgent plist existing,
linting, containing no unsubstituted template placeholders, and
referencing the expected config path. Cluster data without the
marker is a `FAIL` (`PG_VERSION` alone is not ownership). When
`pgdata/postmaster.pid` exists it also probes the cluster socket
(`FAIL` if the pid file exists but the socket refuses); with no pid
file that probe degrades to a `WARN`, so `--verify` of a stopped but
correctly installed home still passes.
`WARN` lines never fail the run; `FAIL` lines do. `--verify` cannot be
combined with `--load` or `--dry-run`. It also cannot be combined with
`--revoke-lan`: pick `--verify` to inspect or `--revoke-lan` to stamp.
A config carrying an unsigned-integer `lanRevokedAt` verifies with a
non-failing `WARN` line naming the stamp (the server denies LAN startup
and requests regardless of expiry); a malformed `lanRevokedAt` is
normally a `FAIL`, because the server rejects that config outright (its
field is `Option<u64>`). Known defect: `--verify` currently matches the
stamp with the prefix pattern `"lanRevokedAt": *[0-9]+`, so a fractional
or suffixed value such as `1.5` yields the non-failing `WARN` instead of
`FAIL` even though the server rejects it. Treat any non-integer
`lanRevokedAt` as failed verification until the installer anchors that
match; this strict type probe is the regression check for that case
(exit 0 only when the field is absent or a non-negative `int`):

```sh
python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); v=d.get("lanRevokedAt"); sys.exit(0 if v is None or (type(v) is int and v>=0) else 1)' "$HOME/Library/Application Support/ERPX Local/private.json"
```

The install run itself verifies as it goes: both roles must log in
over TCP with the passwords from `secrets.env`, both databases must
be owned by their roles, an existing LAN cert/key pair must match
(public-key comparison) before reuse, and existing `private.json`
listen/LAN values that differ from the requested ones produce a
warning instead of a silent no-op.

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
(the certificate still has its own validity window). New certificates
carry the account host name as a SAN alongside the LAN address and the
holding host name, so account-hostname verification can succeed for a
joining device; an existing certificate pair is never regenerated, so
an installation created before that SAN needs a new data home to gain
it.

### Revoking LAN sharing (`--revoke-lan`)

`--revoke-lan` stamps `lanRevokedAt` (current Unix time in seconds) into
the `private.json` of an existing installation that already has LAN
sharing enabled. It changes no other field, deletes no certificate, and
takes no launchd, database, listener, or restart action — the installer
only edits the owned config file:

```sh
ops/macos/install-local-api.sh --revoke-lan --dry-run   # preview only; change nothing
ops/macos/install-local-api.sh --revoke-lan             # stamp the default data home
ops/macos/install-local-api.sh --revoke-lan --data-home "$HOME/Library/Application Support/ERPX Local"
```

Compatible options are only `--data-home PATH` (default as above) and
`--dry-run`, each at most once. Combining `--revoke-lan` with `--load`,
`--verify`, `--lan-listen`, `--lan-days`, `--listen`, `--binary`,
`--database-port`, `--read-databases`, `--jobs-roles`,
`--web-bundle-dir`, `--scanner-env`, `--preview-env`, `--label`, or
`--plist-dir` aborts before anything is changed, because revocation
touches no listener, plist, or database setting (`--verify` stays the
read-only inspection mode; `--revoke-lan` is the stamping mode).

Ownership and file mode are enforced before anything is modified, in
dry-run and real runs alike: `python3` must be on `PATH`; the data home
must exist, must not be a symlink, and must pass the same path checks
as an install (absolute, no dev-cluster components; see Safety rules);
`private.json` inside it must be an existing regular non-symlink file
with mode exactly `0600`, owned by the invoking user's uid, whose
`dataHome` field matches the requested data home exactly; and the
document must validate as this install's owned Local config with
`lanSharing=true` and non-empty `lanListen`/`lanTlsCert`/`lanTlsKey`
(`lanExpiresAt`, when present, an unsigned integer; duplicate keys are
refused). Secret values are never printed while checking. A config
without LAN sharing aborts with `LAN sharing is not enabled ... nothing
to revoke`; a malformed config is refused untouched. A real revocation
still requires macOS and aborts inside a dev workspace; the dry-run
preview warns there and changes nothing.

The stamp is published atomically: the validated copy is written to a
temporary file in the data home, set to mode `0600`, re-checked against
the untouched original (byte comparison, mode, and a fresh
`lanRevokedAt` validation), given the original file's modification
time, and renamed over `private.json`, so the result stays mode `0600`
owned by the invoking user with every other field unchanged. If any
step fails, the original is left unchanged. A preserved pre-revoke copy
(mode `0600`) is kept in the data home for manual recovery only on the
later failures: the installer names it when creating the stamped
temporary file fails, when `private.json` changed during revocation,
when the stamped copy fails validation, or when publishing it fails.
Earlier failures remove the temporary copies instead: creating or
securing the preserved copy, stamping it, or setting mode `0600` on the
stamped copy. On success the installer prints `REVOKED: stamped lanRevokedAt=<seconds>
in <path> ...` and exits 0.

Safe dry-run: `--revoke-lan --dry-run` runs the full validation above,
discards the stamped copy, prints `DRY-RUN: would stamp
lanRevokedAt=<seconds> in <path> atomically (mode 0600 preserved, all
other fields unchanged; no launchd, database, listener or restart
actions)`, and creates or modifies nothing. Run it first whenever the
ownership or mode of `private.json` is in doubt — a refusal there means
the real run would refuse too.

Idempotence: running `--revoke-lan` against an already-revoked config
(including with `--dry-run`) prints `ALREADY REVOKED:
lanRevokedAt=<existing seconds> in <path> (unchanged; ...)` and exits
0 without modifying the file or refreshing the timestamp. The stamp
also survives later install re-runs, which never overwrite an existing
`private.json`. There is no un-revoke option; only a manual config edit
with the server stopped (keeping mode `0600`) removes the stamp, and
sharing then resumes only if `lanExpiresAt` is absent or still future.

Revocation, expiry, and loopback are distinct gates. Expiry is the
optional `lanExpiresAt` written at install time from `--lan-days`:
once the current time reaches it, LAN startup and LAN requests are
denied; with no `lanExpiresAt` there is no time-based denial (the
certificate's own validity window still applies). Revocation is the
explicit `lanRevokedAt` stamp: the mere presence of the field (any
unsigned value, `0` included) denies LAN startup and LAN requests
regardless of `lanExpiresAt` — a far-future expiry does not override
it, and an already-expired sharing stays revoked. Both denials affect
only the LAN TLS listener: the loopback listener (`listen`, default
`127.0.0.1:3320`) and its router carry no LAN gate, so local use keeps
working — a server started with a revoked or expired config logs that
LAN sharing is denied and serves loopback only. Because the installer
performs no restart, an already-running server picks the stamp up on
its next LAN request (it re-reads `private.json` per request); a server
started after revocation never binds the LAN listener at all.

Authenticated requests are not a way around either gate. The LAN gate
runs before downstream authentication and dispatch: a denied request
gets a plain `404 Not Found` and never reaches the handler, with or
without a valid `Authorization` header. When sharing is live, the gate
strips forged edge-identity headers first and downstream session
authentication still decides (`401` unauthenticated, normal dispatch
when authenticated), exactly as on loopback, which has no gate layer.

Physical LAN verification is pending: the installer behavior, server
gates, and authenticated/unauthenticated dispatch above are covered by
the installer self-test and the server's LAN-gate tests, but no real
second-device request over a physical LAN has been performed yet.
Treat a joined device as unverified until that check passes.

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
  `private.json`. `--revoke-lan` is the sole exception: it adds only
  `lanRevokedAt` to an existing `private.json` under the ownership and
  mode checks above, and a normal re-run still preserves that stamp. LAN/listen changes therefore need a new data home or a
  manual config edit; when they differ from the preserved config the
  installer warns with both values instead of silently keeping the old
  ones. `secrets.env` and `private.json` are published atomically
  (temporary file in the data home, then a no-overwrite link), so an
  interrupted write cannot leave a truncated secret or config behind,
  and a reused password must be exactly 64 hex chars — the shape this
  installer generates.
- Argument and path hardening: every option may appear at most once,
  option values starting with `-` are refused, the binary path must be
  absolute, and ports and IPv4 octets with leading zeros are refused
  (so `03100` cannot bypass the reserved-port list and `10.0.0.01`
  cannot be misread as octal). The data home is used exactly as given
  and is never rewritten to its physical path, so `private.json`, the
  rendered plist, installs, and `--verify` all see the same path; its
  longest existing ancestor is resolved read-only (`pwd -P`) only to
  re-check the components, so a symlinked ancestor cannot smuggle in
  a shared dev cluster path. The data home itself must not be a
  symlink, must not be the home directory, and must not already
  contain unrelated top-level entries unless it is already an ERPX
  Local install. Existing cluster data without the ownership marker
  is refused before anything is changed. Role passwords are sent
  to PostgreSQL over stdin, never as a process argument, and both
  roles' TCP logins plus both database owners are verified before the
  install proceeds.
- To remove an installation, boot out the agent, stop PostgreSQL
  with `pg_ctl`, and delete the data home manually.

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
- Installer refuses cluster data without the marker — `pgdata/PG_VERSION`
  exists but `.erpx-local-cluster` is absent, so ownership is not proven
  (`PG_VERSION` alone is never ownership). Choose a new `--data-home`, or
  restore the marker manually only after confirming the cluster really
  is your ERPX Local cluster.
- `role ... cannot log in over TCP` or `database ... is owned by ...` —
  the database-side password or owner drifted from `secrets.env`.
  Reset the role password from `secrets.env` (`ALTER ROLE`) or fix
  ownership (`ALTER DATABASE ... OWNER TO ...`), then re-run; run
  `--verify` to see which checks fail without changing anything.
- `--verify` prints `FAIL` lines — each names the exact file or value;
  fix that item (modes are `0700`/`0600`) and re-run `--verify` until
  it exits 0. `WARN` lines (stopped cluster, missing validator) are
  non-fatal by design.
- `--revoke-lan` refuses to stamp — the message names the exact failed
  check (`python3` missing, symlinked or missing data home/config,
  config mode other than `0600`, config owned by another uid,
  `dataHome` mismatch, LAN sharing not enabled, or malformed config).
  Fix that item and preview with `--revoke-lan --dry-run` before
  re-running; a sharing-off config needs LAN enabled at install time
  (a new data home when the preserved `private.json` has no LAN
  fields), because revocation never creates sharing.
