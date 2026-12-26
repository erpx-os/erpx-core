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
- `python3` on `PATH` — required for exact LAN verification (the parsed
  `lanSharing`/`lanRevokedAt`/`lanExpiresAt`/`lanTailscale*` checks in `--verify`; see
  Verification) and for `--revoke-lan` validation. If `python3` is
  missing from `PATH`, exact LAN verification fails: treat the LAN
  state as unverified. There is no grep fallback for that verdict; a
  `grep`/`sed` match is not a pass. (The grep-based `lan_mismatch`
  pre-check in dry-run/install paths is `WARN`-only and never decides
  `--verify`.)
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
ops/macos/install-local-api.sh --dry-run --web-bundle-dir "$HOME/Library/Application Support/ERPX Local/web-bundle"  # explicit web bundle (see Supported clean install)
```

`--dry-run` and `--verify` are read-only on any host OS (off macOS they
print `WARN` lines and change nothing); `--revoke-lan --dry-run` is
likewise read-only on any host OS. A real install or a real revocation
still requires macOS and still aborts inside a dev workspace. See
Verification and Revoking LAN sharing.

Options: `--data-home PATH` (default
`$HOME/Library/Application Support/ERPX Local`), `--listen ADDR` (loopback
only, default `127.0.0.1:3320`), `--lan-listen IP:PORT` (private IPv4
only, opt-in LAN sharing; with `--lan-tailscale` a Tailscale `100.64/10`
address), `--lan-days N` (sharing expiry; requires
`--lan-listen`), `--lan-tailscale` (opt-in Tailscale LAN for one
confirmed peer only; requires `--lan-listen` and
`--lan-tailscale-peer-nodekey`), `--lan-tailscale-peer-nodekey KEY`
(confirmed peer device identity `nodekey:<64 lowercase hex>`; requires
`--lan-tailscale`), `--database-port N` (owned cluster port: `5432` by
default, or ephemeral `49152`–`65535`), `--read-databases` (separate
control/holding read databases), `--jobs-roles` (jobs roles and
`databases-jobs.json`; on by default), `--label LABEL` (default
`com.erpx.local-api`), `--plist-dir DIR` (default
`~/Library/LaunchAgents`), `--web-bundle-dir DIR` (absolute web bundle
root written as `webBundleDir` in `private.json`; optional — a
clean-install pre-placed `<data-home>/web-bundle` is adopted when it is
omitted), `--scanner-env K=V` / `--preview-env K=V` (repeatable plist
environment), `--binary PATH`, `--load`, `--dry-run`, `--verify`
(read-only; cannot be combined with `--load` or `--dry-run`),
`--revoke-lan` (stamp `lanRevokedAt` in an existing owned config;
compatible only with `--data-home` and `--dry-run` — see Revoking LAN
sharing), `--help`. Each option may be given at most once.

## Supported clean install (pre-placed web bundle)

The supported clean-install path places the built web bundle assets
before the first install run. The installer never builds or fetches a
web bundle; without one the install is API-only and `private.json`
carries no `webBundleDir`.

Place the data home and bundle with mode `0700` before installing (the
installer re-enforces `0700` on the data home, `logs/`, and `pg-socket/`
at install time, but it only validates — never chmods — the web bundle,
so set its mode yourself):

```sh
DH="$HOME/Library/Application Support/ERPX Local"
mkdir -m 700 "$DH" "$DH/web-bundle"
# copy or build the web bundle assets into "$DH/web-bundle"
chmod 700 "$DH" "$DH/web-bundle"
ls -ld "$DH" "$DH/web-bundle"   # both drwx------, owned by you; web-bundle must be a real directory, not a symlink
```

Adoption rules for that pre-placed `<data-home>/web-bundle`
(`wok` in `install-local-api.sh`): it must be an existing non-symlink
directory, owned by the invoking user's uid, and not writable by
group or others (mode `0700` is supported; `0770` is rejected because
it is group-writable, and `0777` likewise fails). Adoption
happens only on a clean install — no `--web-bundle-dir` given and no
existing `private.json` — and is reported as `ADOPTED: pre-placed web
bundle … as webBundleDir`. Passing `--web-bundle-dir PATH` instead
requires an absolute, existing, non-symlink directory that is not
writable by group or others (the uid-ownership requirement applies
under the data home; an external bundle is trusted on the non-symlink
and not-group-or-other-writable checks; `0700` is supported and
`0770` is rejected here too). A bad pre-placed bundle refuses the run
even when `--web-bundle-dir` is also given; fix or remove
`<data-home>/web-bundle` first (see Troubleshooting).

Preview, install, then verify — in that order:

```sh
ops/macos/install-local-api.sh --dry-run
# expect: DRY-RUN: would adopt pre-placed web bundle … as webBundleDir
#         DRY-RUN: config webBundleDir=<data-home>/web-bundle
#         no DRY-RUN: WARN lines (any WARN is a failed verification)

ops/macos/install-local-api.sh            # install only; add --load to bootstrap
ops/macos/install-local-api.sh --verify   # read-only; exits 1 on any FAIL
```

No config rewriting: `private.json` is written once, only when absent,
by no-overwrite publish, and is never rewritten on re-run — including
its `webBundleDir`. `client.json`, `databases-jobs.json`, the LAN
certificate pair, and existing `secrets.env` values are likewise
preserved (`SKIPPED`); a later `--web-bundle-dir`, pre-placed bundle,
listen, LAN, database-port, or read-database change only warns that the
preserved value differs. Serving a different bundle therefore needs a
new data home or a manual config edit with the server stopped (keep
mode `0600`). Immediately before publishing a new `private.json`, the
installer revalidates the bundle (symlink, ownership, mode, and
device/inode identity captured before install); a bundle changed
mid-install aborts the config write — fix ownership/mode or replace the
directory, then re-run.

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
  secrets and never commit them. Written once, only when absent. It
  carries `webBundleDir` only when the bundle was resolved at first
  install (explicit `--web-bundle-dir`, or an adopted clean-install
  pre-placed `web-bundle/`); an API-only install omits the field.
- `web-bundle/` — only when pre-placed by you before a clean install
  (mode `0700`, owned by you, real directory; see Supported clean
  install). The installer adopts it as `webBundleDir` and never creates,
  copies, or chmods its contents; an explicit `--web-bundle-dir` may
  instead point outside the data home.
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
ops/macos/install-local-api.sh --verify --web-bundle-dir "$HOME/Library/Application Support/ERPX Local/web-bundle"
```

It prints one `OK:`/`FAIL:`/`WARN:` line per check and exits 1 if any
check failed: data-home existence, symlink state and mode `0700`;
unrelated top-level entries; cluster marker and `PG_VERSION`;
`secrets.env` presence, mode `0600`, and both passwords being 64 hex
chars; `private.json` presence, mode `0600`, `listen` and `dataHome`
matching the requested values, and both database URLs targeting the
owned loopback databases; `client.json` presence, mode `0600`,
version `1`, `baseUrl` matching the config listen, and `holdingSlug`
`local`; web bundle trust (`config webBundleDir` matching
`--web-bundle-dir` when given and passing the same non-symlink,
not-group-or-other-writable (`0700` supported, `0770` rejected),
owned-under-the-data-home checks — `FAIL`
otherwise; a pre-placed `web-bundle/` passing them is `OK`, failing
them is `FAIL`, and one unreferenced by the config is a non-failing
`WARN` because the config is preserved unchanged); LAN sharing consistency (config fields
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
With LAN sharing enabled, a config carrying a valid unsigned-integer
`lanRevokedAt` stamp verifies with a non-failing `WARN` line naming the
stamp (`config LAN sharing is REVOKED (lanRevokedAt=<seconds>)`; the
server denies LAN startup and requests regardless of expiry). A
malformed stamp — fractional such as `1.5`/`1.0`, negative, above
`18446744073709551615`, a string, or a boolean — is a `FAIL`
(`config lanRevokedAt is malformed`), because the server rejects that
config outright (its field is `Option<u64>`); `lanExpiresAt` is judged
the same way (`config lanExpiresAt is malformed`). With LAN sharing
off, any non-`null` `lanRevokedAt` (likewise `lanExpiresAt`) is an
orphan and is a `FAIL` (`config ... is present while LAN sharing is
off`), matching the server's rejection of LAN fields without sharing;
an absent or `null` stamp is accepted in both modes.

The exact LAN check is `--verify`'s built-in `python3` parse of
`private.json` (UTF-8 `json.load` with a duplicate-key hook): a
duplicate key at any level, invalid JSON, or a non-object top-level
document yields no parse output. Sharing is on only when
`lanSharing` parses as JSON `true`; each of `lanRevokedAt` and
`lanExpiresAt` then classifies as absent, `null`, an `int` within
`0`–`18446744073709551615` (booleans are not `int` here), or malformed.
Values above `18446744073709551615` therefore fail `--verify` as
malformed (or present-while-off) instead of passing. No separate
external probe counts; this built-in parse is the exact verification,
and there is no grep fallback for it.

Diagnostics split three ways on the `python3` state — missing on
`PATH`, present but failing a `python3 -c pass` probe (e.g. the macOS
stub without Command Line Tools), or present and running:

- Missing (`command -v python3` fails): one `FAIL` —
  `exact LAN verification unavailable (python3 missing on PATH); LAN
  state unverified` — and the LAN on/off branch is skipped. Treat the
  LAN state as unverified, install `python3` or put it on `PATH`, and
  re-run `--verify`.
- Broken (found, but `python3 -c pass` fails): one `FAIL` —
  `exact LAN verification unavailable (python3 interpreter failure);
  LAN state unverified` — and the LAN on/off branch is skipped. The
  config may be valid; fix the interpreter (install the Command Line
  Tools or put a working `python3` on `PATH`) and re-run `--verify`
  instead of treating the config as malformed.
- Present and running, but the parse yields nothing: one `FAIL` —
  `config is not valid JSON (exact parse failed)` — and the LAN
  on/off branch is skipped. This message conflates invalid JSON,
  duplicate keys, and a non-object document; it occurs only when
  `python3` itself runs but the check fails. It still fails closed.

The `client.json` and jobs-manifest version checks use the same
three-way split: missing `python3` gives `FAIL: ... version
unverified (python3 missing on PATH; exact JSON parsing
unavailable)`, a broken interpreter gives `FAIL: ... version
unverified (python3 interpreter failure; exact JSON parsing
unavailable)`, and only a running `python3` whose parse/version
check fails yields `FAIL: ... has no version 1`.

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

### Tailscale LAN sharing (opt-in, one confirmed peer)

Off unless `--lan-tailscale` is given together with `--lan-listen` and
`--lan-tailscale-peer-nodekey`. This is an explicit owner opt-in with
existing defaults unchanged: plain `--lan-listen` still accepts only
RFC1918 IPv4 and still rejects the `100.64/10` CGNAT range, and no
Tailscale field is written unless the opt-in is given. With the opt-in,
`--lan-listen` must be a Tailscale IPv4 address in `100.64/10` on a
non-reserved port, the installer verifies that address is assigned to
this host (`tailscale ip -4` must list it; a real install refuses
otherwise, while `--dry-run` warns and writes nothing), and the config
gains `lanTailscaleEnabled=true` and `lanTailscalePeerNodeKey` next to
the usual LAN fields. The certificate SAN already covers the listen
address, so TLS pinning is unchanged.

Confirm the peer identity on the host before enabling: run
`tailscale whois --json <peer Tailscale IP>` and pass that device's
`NodeKey` (or `PublicKey`) value — `nodekey:` followed by 64 lowercase
hex characters — as `--lan-tailscale-peer-nodekey`. A node key is a
public device identity, not a secret, but it is exact: a changed,
revoked, expired, or simply different peer device does not match. The
server re-checks the actual connected peer on every LAN request
against the trusted local Tailscale daemon and denies the request
(plain 404) on any mismatch or lookup failure; loopback use and the
RFC1918 LAN path are unaffected. Revocation (`--revoke-lan`), expiry
(`--lan-days`), and closing LAN sharing deny Tailscale requests the
same way as plain LAN requests. `--lan-tailscale` cannot be combined
with `--revoke-lan`. Enabling Tailscale needs a server build whose
Local configuration accepts the two `lanTailscale*` fields; older
builds reject such a config outright and start nothing on LAN. An
existing `private.json` is never rewritten, so a Tailscale change on
an established install needs a new data home or a manual config edit
with the server stopped (keeping mode `0600`).

`--verify` judges the Tailscale fields with the same exact JSON parse:
a valid enabled pair on a `100.64/10` listen verifies with `OK: config
enables Tailscale LAN for one confirmed peer`; an enabled field with a
missing or malformed node key, or with a non-Tailscale listen address,
is a `FAIL` (`config Tailscale LAN fields are malformed or
incomplete`); Tailscale fields present while LAN sharing is off are a
`FAIL` (`config Tailscale LAN fields are present while LAN sharing is
off`), matching the server's rejection of orphan LAN fields.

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
`--verify`, `--lan-listen`, `--lan-days`, `--lan-tailscale`,
`--lan-tailscale-peer-nodekey`, `--listen`, `--binary`,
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
(`lanExpiresAt`, when present, an unsigned `u64` integer
(`0`–`18446744073709551615`); duplicate keys or a non-object document
are refused). Secret values are never printed while checking. A config
with LAN sharing off and no LAN fields (`lanListen`/`lanTlsCert`/
`lanTlsKey`/`lanExpiresAt`/`lanRevokedAt` all absent or `null`) aborts
with `LAN sharing is not enabled ... nothing to revoke`; a
sharing-off config carrying any non-`null` LAN field is not a valid
owned Local document and is refused untouched with `... is not a
valid owned Local document; refusing to stamp ...` instead. A
malformed config is likewise refused untouched. A real revocation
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
  (printed as `SKIPPED`), and never overwrites `private.json`,
  `client.json`, or `databases-jobs.json` (no-overwrite publish; a
  value that differs from the preserved config only warns, including
  `webBundleDir`). Existing `secrets.env` values are reused as-is and
  the file is never replaced; only missing read/jobs passwords are
  appended to it. `--revoke-lan` is the sole exception: it adds only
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
- Installer refuses the pre-placed web bundle (`not a non-symlink
  directory owned by uid … and not writable by group or others`) —
  replace a symlink with a real directory, `chown` it to the invoking
  user, and remove group- and other-write access (`chmod 700
  <data-home>/web-bundle` is the supported placement; `0770` is
  rejected as group-writable), or remove `<data-home>/web-bundle` and
  pass an explicit `--web-bundle-dir`. The same refusal applies to an
  explicit `--web-bundle-dir`, and a bad pre-placed bundle refuses even
  when an explicit directory is given. Preview the fix with `--dry-run`
  before re-running. If the message says the bundle `changed during install`,
  leave it untouched for the whole run and re-run so it is revalidated.
- Pre-placed bundle is ignored (`not referenced by config
  webBundleDir; preserved unchanged`) — the install already has a
  `private.json` without that bundle, and the installer never rewrites
  it. Serve the bundle from a new data home (clean install above) or by
  editing `webBundleDir` in `private.json` manually with the server
  stopped (keep mode `0600`), then re-check with `--verify`.
- `--verify` prints `FAIL` lines — each names the exact file or value;
  fix that item (modes are `0700`/`0600`) and re-run `--verify` until
  it exits 0. `WARN` lines (stopped cluster, missing validator) are
  non-fatal by design.
- Exact LAN verification unavailable (`python3` missing or broken) —
  `--verify` prints `FAIL: exact LAN verification unavailable
  (python3 missing on PATH); LAN state unverified` when no `python3`
  is found, or `FAIL: exact LAN verification unavailable (python3
  interpreter failure); LAN state unverified` when a found `python3`
  fails to run (e.g. the macOS stub); both skip the LAN on/off branch
  and exit nonzero, and there is no grep fallback. Put a working
  `python3` on `PATH` and re-run `--verify` (its built-in parse is
  the exact check); in the interpreter-failure case the config may be
  valid — fix the interpreter, not the config. Only when `python3`
  runs but the parse produces nothing does it print `FAIL: config is
  not valid JSON (exact parse failed)` — invalid JSON, duplicate keys,
  or a non-object document; fix the config in that case. The
  `client.json`/jobs version checks distinguish the same three states
  (`... version unverified (python3 missing on PATH ...)` /
  `... version unverified (python3 interpreter failure ...)` /
  `... has no version 1`).
- `--revoke-lan` refuses to stamp — the shell-level refusals name the
  failed check (`python3` missing, symlinked or missing data
  home/config, config mode other than `0600`, config owned by another
  uid, or LAN sharing not enabled with no LAN fields). A `dataHome`
  mismatch, malformed config (invalid, duplicate-key, or non-object
  JSON), invalid LAN fields, orphan LAN fields on a sharing-off
  config, and a broken `python3` interpreter all share `... is not a
  valid owned Local document; refusing to stamp ...` and must be
  inspected manually in the config.
  Fix that item and preview with `--revoke-lan --dry-run` before
  re-running; a sharing-off config needs LAN enabled at install time
  (a new data home when the preserved `private.json` has no LAN
  fields), because revocation never creates sharing.
