#!/usr/bin/env bash
set -euo pipefail

DH="$HOME/Library/Application Support/ERPX Local"
LISTEN="127.0.0.1:3320"
LAN=""
LAN_DAYS=""
BIN="/usr/local/bin/erpx-server"
LOAD=0
DRY=0
EXPIRY=""
UN="$(id -un)"
GN="$(id -gn)"
U_ID="$(id -u)"

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }
warn() { printf 'WARN: %s\n' "$*" >&2; }
xe() { printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g' -e 's/[\\&|]/\\&/g'; }
je() { printf '%s' "$1" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g'; }

usage() {
  cat <<'EOF'
Usage: install-local-api.sh [options]
  --data-home PATH     Owned data home (default: ~/Library/Application Support/ERPX Local)
  --listen ADDR        Loopback listen address (default: 127.0.0.1:3320)
  --lan-listen IP:PORT Opt-in LAN sharing listen (private IPv4 only)
  --lan-days N         LAN sharing expiry in days (requires --lan-listen)
  --binary PATH        erpx-server binary (default: /usr/local/bin/erpx-server)
  --load               Bootstrap the LaunchAgent after installing
  --dry-run            Print planned actions and rendered plist; change nothing
  --help               Show this help
EOF
}

reserved() {
  case "$1" in
    3000|3001|3100|3101|3103|5432|5433|5435|8080) return 0 ;;
  esac
  [ "$1" -ge 3200 ] && [ "$1" -le 3299 ]
}

valid_port() {
  case "$1" in
    ''|*[!0-9]*) return 1 ;;
  esac
  if [ "$1" -lt 1 ] || [ "$1" -gt 65535 ]; then
    return 1
  fi
  if reserved "$1"; then
    return 1
  fi
  return 0
}

busy() {
  if command -v nc >/dev/null 2>&1; then
    nc -z -w 2 127.0.0.1 5432 >/dev/null 2>&1
  else
    (exec 3<>"/dev/tcp/127.0.0.1/5432") 2>/dev/null
  fi
}

render() {
  sed -e "s|/Users/fluke|$(xe "$HOME")|g" \
      -e "s|>fluke<|>$(xe "$UN")<|g" \
      -e "s|>staff<|>$(xe "$GN")<|g" \
      -e "s|/var/lib/erpx-local/private.json|$(xe "$CFG")|g" \
      -e "s|/var/lib/erpx-local/logs/local-api\.error\.log|$(xe "$LOGD/local-api.error.log")|g" \
      -e "s|/var/lib/erpx-local/logs/local-api\.log|$(xe "$LOGD/local-api.log")|g" \
      -e "s|/var/lib/erpx-local|$(xe "$DH")|g" \
      -e "s|/usr/local/bin/erpx-server|$(xe "$BIN")|g" "$TPL"
}

has_table() {
  local t=""
  t="$(psql -h "$SOCK" -U postgres -d "$CTL_DB" -tAc "SELECT 1 FROM information_schema.tables WHERE table_name='holding_bindings'" 2>/dev/null || true)"
  [ "$t" = "1" ]
}

seed() {
  if ! has_table; then
    printf 'DEFERRED: holding_bindings table absent in %s (server applies Control migrations at first start); re-run after first start to seed\n' "$CTL_DB"
    return 0
  fi
  psql -h "$SOCK" -U postgres -d "$CTL_DB" -v ON_ERROR_STOP=1 -c "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES('h001','local','Local','HOLDING_H001_DB','HOLDING_H001_READ_DB','HOLDING_H001_FILES','active') ON CONFLICT(holding_id) DO NOTHING"
  printf 'SEEDED: holding_bindings h001/local in %s (idempotent)\n' "$CTL_DB"
}

mkrole() {
  local found=""
  found="$(psql -h "$SOCK" -U postgres -d postgres -tAc "SELECT 1 FROM pg_roles WHERE rolname='$1'")"
  if [ "$found" = "1" ]; then
    printf 'SKIPPED: role %s exists\n' "$1"
    return 0
  fi
  psql -h "$SOCK" -U postgres -d postgres -v ON_ERROR_STOP=1 -c "CREATE ROLE \"$1\" LOGIN NOCREATEDB NOCREATEROLE PASSWORD '$2'"
  printf 'CREATED: role %s (NOCREATEDB NOCREATEROLE)\n' "$1"
}

mkdb() {
  local found=""
  found="$(psql -h "$SOCK" -U postgres -d postgres -tAc "SELECT 1 FROM pg_database WHERE datname='$1'")"
  if [ "$found" = "1" ]; then
    printf 'SKIPPED: database %s exists\n' "$1"
    return 0
  fi
  createdb -h "$SOCK" -U postgres -O "$2" "$1"
  printf 'CREATED: database %s OWNER %s\n' "$1" "$2"
}

while [ $# -gt 0 ]; do
  case "$1" in
    --data-home) [ $# -ge 2 ] || die "--data-home needs a value"; DH="$2"; shift 2 ;;
    --listen) [ $# -ge 2 ] || die "--listen needs a value"; LISTEN="$2"; shift 2 ;;
    --lan-listen) [ $# -ge 2 ] || die "--lan-listen needs a value"; LAN="$2"; shift 2 ;;
    --lan-days) [ $# -ge 2 ] || die "--lan-days needs a value"; LAN_DAYS="$2"; shift 2 ;;
    --binary) [ $# -ge 2 ] || die "--binary needs a value"; BIN="$2"; shift 2 ;;
    --load) LOAD=1; shift ;;
    --dry-run) DRY=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown argument: $1 (try --help)" ;;
  esac
done

[ "$(uname -s)" = "Darwin" ] || die "macOS only (uname: $(uname -s))"
[ -z "${ERPX_DEV_WORKSPACE_KEY:-}" ] || die "ERPX_DEV_WORKSPACE_KEY is set; never run the Local installer inside a dev workspace"
case "$DH" in
  /*) ;;
  *) die "--data-home must be an absolute path: $DH" ;;
esac

rest="$DH"
ncomp=1
badcomp=0
while :; do
  case "$rest" in
    */*) comp="${rest%%/*}"; rest="${rest#*/}" ;;
    *) comp="$rest"; rest="" ;;
  esac
  if [ -n "$comp" ]; then
    ncomp=$((ncomp + 1))
    case "$comp" in
      .|..) badcomp=1 ;;
    esac
    case "$comp" in
      *erpx_dev*|*erpx_stage*|*erpx_test*)
        die "data home component '$comp' matches a shared dev cluster path; refusing: $DH" ;;
    esac
  fi
  if [ -z "$rest" ]; then
    break
  fi
done
[ "$ncomp" -ge 3 ] || die "data home needs at least 3 path components (got $ncomp): $DH"
[ "$badcomp" = 0 ] || die "data home must not contain . or .. components: $DH"

case "$LISTEN" in
  "127.0.0.1:"*) PORT="${LISTEN#127.0.0.1:}" ;;
  "[::1]:"*) PORT="${LISTEN#\[::1\]:}" ;;
  *) die "--listen must be a loopback address (127.0.0.1:port or [::1]:port): $LISTEN" ;;
esac
if ! valid_port "$PORT"; then
  die "--listen port is reserved or invalid: $LISTEN"
fi

LAN_IP=""
if [ -n "$LAN" ]; then
  LAN_IP="${LAN%:*}"
  LAN_PORT="${LAN##*:}"
  if ! valid_port "$LAN_PORT"; then
    die "--lan-listen port is reserved or invalid: $LAN"
  fi
  case "$LAN_IP" in
    10.*) ;;
    192.168.*) ;;
    172.1[6-9].*|172.2[0-9].*|172.3[0-1].*) ;;
    *) die "--lan-listen must be a private IPv4 address (10/8, 172.16/12, 192.168/16): $LAN" ;;
  esac
  oct="$LAN_IP"
  noct=0
  while :; do
    case "$oct" in
      *.*) oval="${oct%%.*}"; oct="${oct#*.}" ;;
      *) oval="$oct"; oct="" ;;
    esac
    noct=$((noct + 1))
    case "$oval" in
      ''|*[!0-9]*) die "--lan-listen must be an IPv4 address: $LAN" ;;
    esac
    [ "$oval" -le 255 ] || die "--lan-listen IPv4 octet out of range: $LAN"
    if [ -z "$oct" ]; then
      break
    fi
  done
  [ "$noct" = 4 ] || die "--lan-listen must be an IPv4 address: $LAN"
fi

if [ -n "$LAN_DAYS" ]; then
  [ -n "$LAN" ] || die "--lan-days requires --lan-listen"
  case "$LAN_DAYS" in
    ''|*[!0-9]*) die "--lan-days must be a positive integer: $LAN_DAYS" ;;
  esac
  if [ "$LAN_DAYS" -lt 1 ] || [ "$LAN_DAYS" -gt 3650 ]; then
    die "--lan-days must be between 1 and 3650: $LAN_DAYS"
  fi
  EXPIRY=$(( $(date +%s) + 10#$LAN_DAYS * 86400 ))
fi

PGD="$DH/pgdata"
SOCK="$DH/pg-socket"
LOGD="$DH/logs"
CFG="$DH/private.json"
SEC="$DH/secrets.env"
MARK="$DH/.erpx-local-cluster"
CRT="$DH/lan.crt"
KEY="$DH/lan.key"
PST="$HOME/Library/LaunchAgents/com.erpx.local-api.plist"
CTL_DB="erpx_local_control"
HLD_DB="erpx_local_holding"
CTL_ROLE="${CTL_DB}_app"
HLD_ROLE="${HLD_DB}_app"
SDIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
TPL="$SDIR/com.erpx.local-api.plist"
[ -f "$TPL" ] || die "plist template not found: $TPL"

have_mark=0
have_cfg=0
have_sec=0
have_pgd=0
have_crt=0
if [ -e "$MARK" ]; then
  have_mark=1
fi
if [ -e "$PGD/PG_VERSION" ]; then
  have_pgd=1
  have_mark=1
fi
if [ -f "$CFG" ]; then
  have_cfg=1
fi
if [ -f "$SEC" ]; then
  have_sec=1
fi
if [ -f "$CRT" ] && [ -f "$KEY" ]; then
  have_crt=1
fi

for t in pg_ctl initdb psql createdb openssl; do
  if ! command -v "$t" >/dev/null 2>&1; then
    if [ "$DRY" = 1 ]; then
      printf 'DRY-RUN: WARN planned prerequisite missing on PATH: %s\n' "$t"
    else
      die "required tool not on PATH: $t (install PostgreSQL 18 and put its bin directory on PATH)"
    fi
  fi
done
if command -v pg_ctl >/dev/null 2>&1; then
  pgv="$(pg_ctl --version 2>/dev/null || true)"
  case "$pgv" in
    *" 18."*) ;;
    *)
      if [ "$DRY" = 1 ]; then
        printf 'DRY-RUN: WARN planned PostgreSQL 18 check differs, found: %s\n' "$pgv"
      else
        die "PostgreSQL 18 required on PATH, found: $pgv"
      fi
      ;;
  esac
fi
if [ ! -x "$BIN" ]; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned binary check would fail, not executable: %s\n' "$BIN"
  else
    die "server binary missing or not executable: $BIN (pass --binary PATH)"
  fi
fi
if [ "$have_mark" = 0 ] && [ "$DRY" = 0 ] && busy; then
  die "127.0.0.1:5432 already accepts connections and $MARK is absent: a cluster that is not ERPX Local owns the port; refusing to share it (stop that cluster or pick another --data-home)"
fi
if [ -L "$DH" ]; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned data home check would fail, symlink: %s\n' "$DH"
  else
    die "data home is a symlink; refusing: $DH"
  fi
fi
if [ -e "$DH" ] && [ ! -d "$DH" ]; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned data home check would fail, not a directory: %s\n' "$DH"
  else
    die "data home exists and is not a directory: $DH"
  fi
fi

if [ "$DRY" = 1 ]; then
  printf 'DRY-RUN: plan for data home %s (nothing will be executed)\n' "$DH"
  if [ "$have_mark" = 0 ]; then
    printf 'DRY-RUN: would verify 127.0.0.1:5432 is free (no ERPX Local marker at %s yet)\n' "$MARK"
  else
    printf 'DRY-RUN: SKIPPED port ownership check; ERPX Local marker present at %s\n' "$MARK"
  fi
  printf 'DRY-RUN: would create %s (mode 0700), %s and %s\n' "$DH" "$LOGD" "$SOCK"
  if [ "$have_sec" = 1 ]; then
    printf 'DRY-RUN: SKIPPED password generation; %s exists\n' "$SEC"
  elif [ "$have_cfg" = 1 ]; then
    printf 'DRY-RUN: SKIPPED password generation; would reuse values from %s into %s\n' "$CFG" "$SEC"
  else
    printf 'DRY-RUN: would generate two passwords (openssl rand -hex 32) into %s (mode 0600, never printed)\n' "$SEC"
  fi
  if [ "$have_pgd" = 1 ]; then
    printf 'DRY-RUN: SKIPPED initdb; owned cluster data exists at %s\n' "$PGD"
  else
    printf 'DRY-RUN: would run: initdb -D "%s" -U postgres --auth-local=trust --auth-host=scram-sha-256\n' "$PGD"
    printf 'DRY-RUN: would set port=5432, listen_addresses=127.0.0.1, unix_socket_directories=%s in %s\n' "$SOCK" "$PGD/postgresql.conf"
  fi
  printf 'DRY-RUN: would write cluster marker %s if absent\n' "$MARK"
  printf 'DRY-RUN: would start owned cluster if not running: pg_ctl -D "%s" -l "%s" -w start (socket dir %s)\n' "$PGD" "$LOGD/postgres.log" "$SOCK"
  printf 'DRY-RUN: would create role %s LOGIN NOCREATEDB NOCREATEROLE if absent (password from %s)\n' "$CTL_ROLE" "$SEC"
  printf 'DRY-RUN: would create role %s LOGIN NOCREATEDB NOCREATEROLE if absent (password from %s)\n' "$HLD_ROLE" "$SEC"
  printf 'DRY-RUN: would create database %s OWNER %s if absent\n' "$CTL_DB" "$CTL_ROLE"
  printf 'DRY-RUN: would create database %s OWNER %s if absent\n' "$HLD_DB" "$HLD_ROLE"
  if [ -n "$LAN" ]; then
    if [ "$have_crt" = 1 ]; then
      printf 'DRY-RUN: SKIPPED LAN certificate generation; %s and %s exist\n' "$CRT" "$KEY"
    else
      cdays=825
      if [ -n "$LAN_DAYS" ]; then
        cdays="$LAN_DAYS"
      fi
      printf 'DRY-RUN: would generate self-signed LAN cert/key: openssl req -x509 -newkey rsa:2048 -nodes -keyout "%s" -out "%s" -days %s (SAN IP:%s,DNS:local.erpx.local); key chmod 0600; would print SHA-256 DER fingerprint\n' "$KEY" "$CRT" "$cdays" "$LAN_IP"
    fi
  fi
  if [ "$have_cfg" = 1 ]; then
    printf 'DRY-RUN: SKIPPED config write; %s exists and is never overwritten\n' "$CFG"
  else
    printf 'DRY-RUN: would write %s (mode 0600): listen %s, database postgres://%s:<password>@127.0.0.1:5432/%s, holdingDatabase postgres://%s:<password>@127.0.0.1:5432/%s\n' "$CFG" "$LISTEN" "$CTL_ROLE" "$CTL_DB" "$HLD_ROLE" "$HLD_DB"
    if [ -n "$LAN" ]; then
      if [ -n "$EXPIRY" ]; then
        printf 'DRY-RUN: config LAN fields: lanSharing=true, lanListen=%s, lanTlsCert=%s, lanTlsKey=%s, lanExpiresAt=%s\n' "$LAN" "$CRT" "$KEY" "$EXPIRY"
      else
        printf 'DRY-RUN: config LAN fields: lanSharing=true, lanListen=%s, lanTlsCert=%s, lanTlsKey=%s (no expiry)\n' "$LAN" "$CRT" "$KEY"
      fi
    fi
  fi
  printf 'DRY-RUN: would seed holding_bindings (h001/local) in %s via socket superuser once the table exists; otherwise DEFERRED until after first server start (server applies Control migrations at startup)\n' "$CTL_DB"
  printf 'DRY-RUN: would verify executable server binary %s\n' "$BIN"
  printf 'DRY-RUN: would write rendered plist to %s\n' "$PST"
  printf 'PLIST_BEGIN\n'
  render
  printf 'PLIST_END\n'
  if [ "$LOAD" = 1 ]; then
    printf 'DRY-RUN: would run: launchctl bootstrap gui/%s "%s"\n' "$U_ID" "$PST"
  else
    printf 'DRY-RUN: would NOT load the LaunchAgent (no --load given)\n'
  fi
  printf 'DRY-RUN: no directories, clusters, databases, secrets, certificates, config or plist files were created or modified\n'
  exit 0
fi

umask 077
mkdir -p "$DH" "$LOGD" "$SOCK"
chmod 700 "$DH" "$LOGD" "$SOCK"
printf 'READY: data home %s (mode 0700)\n' "$DH"

cpw=""
hpw=""
if [ "$have_sec" = 1 ]; then
  printf 'SKIPPED: %s exists; reusing passwords\n' "$SEC"
  cpw="$(sed -n 's/^ERPX_LOCAL_CONTROL_PASSWORD=//p' "$SEC" | head -n 1)"
  hpw="$(sed -n 's/^ERPX_LOCAL_HOLDING_PASSWORD=//p' "$SEC" | head -n 1)"
  case "$cpw" in
    ''|*[!0-9a-fA-F]*) die "secrets file has a missing or non-hex control password; refusing: $SEC" ;;
  esac
  case "$hpw" in
    ''|*[!0-9a-fA-F]*) die "secrets file has a missing or non-hex holding password; refusing: $SEC" ;;
  esac
elif [ "$have_cfg" = 1 ]; then
  cpw="$(sed -n 's|.*erpx_local_control_app:\([^@]*\)@127\.0\.0\.1:5432/erpx_local_control.*|\1|p' "$CFG" | head -n 1)"
  hpw="$(sed -n 's|.*erpx_local_holding_app:\([^@]*\)@127\.0\.0\.1:5432/erpx_local_holding.*|\1|p' "$CFG" | head -n 1)"
  case "$cpw" in
    ''|*[!0-9a-fA-F]*) die "secrets file missing and control password not recoverable as hex from $CFG; refusing to overwrite it" ;;
  esac
  case "$hpw" in
    ''|*[!0-9a-fA-F]*) die "secrets file missing and holding password not recoverable as hex from $CFG; refusing to overwrite it" ;;
  esac
  printf 'ERPX_LOCAL_CONTROL_PASSWORD=%s\n' "$cpw" > "$SEC"
  printf 'ERPX_LOCAL_HOLDING_PASSWORD=%s\n' "$hpw" >> "$SEC"
  chmod 600 "$SEC"
  printf 'RECOVERED: passwords extracted from existing %s into %s (0600)\n' "$CFG" "$SEC"
else
  cpw="$(openssl rand -hex 32)"
  hpw="$(openssl rand -hex 32)"
  printf 'ERPX_LOCAL_CONTROL_PASSWORD=%s\n' "$cpw" > "$SEC"
  printf 'ERPX_LOCAL_HOLDING_PASSWORD=%s\n' "$hpw" >> "$SEC"
  chmod 600 "$SEC"
  printf 'WROTE: %s (0600, values never printed)\n' "$SEC"
fi

if [ "$have_pgd" = 1 ]; then
  printf 'SKIPPED: owned cluster data exists at %s\n' "$PGD"
else
  initdb -D "$PGD" -U postgres --auth-local=trust --auth-host=scram-sha-256
  sq="$(printf '%s' "$SOCK" | sed "s/'/''/g")"
  printf "port = 5432\n" >> "$PGD/postgresql.conf"
  printf "listen_addresses = '127.0.0.1'\n" >> "$PGD/postgresql.conf"
  printf "unix_socket_directories = '%s'\n" "$sq" >> "$PGD/postgresql.conf"
  printf 'INITDB: owned cluster at %s (superuser postgres, local socket trust)\n' "$PGD"
fi
if [ ! -e "$MARK" ]; then
  printf 'erpx-local owned cluster (created by install-local-api.sh)\n' > "$MARK"
  chmod 600 "$MARK"
  printf 'WROTE: cluster marker %s\n' "$MARK"
fi

if pg_ctl -D "$PGD" status >/dev/null 2>&1; then
  printf 'SKIPPED: owned cluster already running\n'
else
  pg_ctl -D "$PGD" -l "$LOGD/postgres.log" -w start
  printf 'STARTED: owned cluster on 127.0.0.1:5432 (socket %s)\n' "$SOCK"
fi
n=0
until psql -h "$SOCK" -U postgres -d postgres -tAc 'SELECT 1' >/dev/null 2>&1; do
  n=$((n + 1))
  if [ "$n" -gt 30 ]; then
    die "owned cluster did not accept socket connections after 30s; see $LOGD/postgres.log"
  fi
  sleep 1
done

mkrole "$CTL_ROLE" "$cpw"
mkrole "$HLD_ROLE" "$hpw"
mkdb "$CTL_DB" "$CTL_ROLE"
mkdb "$HLD_DB" "$HLD_ROLE"

if [ -n "$LAN" ]; then
  if [ "$have_crt" = 1 ]; then
    printf 'SKIPPED: LAN certificate exists at %s\n' "$CRT"
  else
    cdays=825
    if [ -n "$LAN_DAYS" ]; then
      cdays="$LAN_DAYS"
    fi
    cnf="$(mktemp "$DH/.lan-openssl.XXXXXX")"
    {
      printf '[req]\n'
      printf 'prompt = no\n'
      printf 'distinguished_name = dn\n'
      printf 'x509_extensions = v3\n'
      printf '[dn]\n'
      printf 'CN = local.erpx.local\n'
      printf '[v3]\n'
      printf 'subjectAltName = IP:%s,DNS:local.erpx.local\n' "$LAN_IP"
    } > "$cnf"
    openssl req -x509 -newkey rsa:2048 -nodes -keyout "$KEY" -out "$CRT" -days "$cdays" -config "$cnf"
    rm -f "$cnf"
    chmod 600 "$KEY"
    printf 'GENERATED: LAN certificate %s (key 0600)\n' "$CRT"
  fi
  fp="$(openssl x509 -in "$CRT" -outform DER | openssl dgst -sha256 | sed 's/^.*= //')"
  printf 'LAN CERT SHA-256 FINGERPRINT: %s\n' "$fp"
fi

if [ "$have_cfg" = 1 ]; then
  printf 'SKIPPED: %s exists; never overwritten\n' "$CFG"
  if [ -n "$LAN" ]; then
    warn "existing $CFG is preserved unchanged; LAN or listen changes need a new data home or a manual config edit"
  fi
else
  {
    printf '{\n'
    printf '  "version": 1,\n'
    printf '  "mode": "local",\n'
    printf '  "transport": "direct-loopback",\n'
    printf '  "listen": "%s",\n' "$(je "$LISTEN")"
    printf '  "dataHome": "%s",\n' "$(je "$DH")"
    printf '  "database": {"url": "postgres://%s:%s@127.0.0.1:5432/%s"},\n' "$CTL_ROLE" "$cpw" "$CTL_DB"
    if [ -n "$LAN" ]; then
      printf '  "holdingDatabase": {"url": "postgres://%s:%s@127.0.0.1:5432/%s"},\n' "$HLD_ROLE" "$hpw" "$HLD_DB"
      printf '  "lanSharing": true,\n'
      printf '  "lanListen": "%s",\n' "$(je "$LAN")"
      printf '  "lanTlsCert": "%s",\n' "$(je "$CRT")"
      if [ -n "$EXPIRY" ]; then
        printf '  "lanTlsKey": "%s",\n' "$(je "$KEY")"
        printf '  "lanExpiresAt": %s\n' "$EXPIRY"
      else
        printf '  "lanTlsKey": "%s"\n' "$(je "$KEY")"
      fi
    else
      printf '  "holdingDatabase": {"url": "postgres://%s:%s@127.0.0.1:5432/%s"}\n' "$HLD_ROLE" "$hpw" "$HLD_DB"
    fi
    printf '}\n'
  } > "$CFG"
  chmod 600 "$CFG"
  printf 'WROTE: %s (0600)\n' "$CFG"
fi

seed

mkdir -p "$(dirname "$PST")"
if [ -e "$PST" ]; then
  render > "$PST"
  printf 'WROTE: %s (updated from template)\n' "$PST"
else
  render > "$PST"
  printf 'WROTE: %s\n' "$PST"
fi

if [ "$LOAD" = 1 ]; then
  if launchctl bootstrap "gui/$U_ID" "$PST"; then
    printf 'LOADED: com.erpx.local-api via launchctl bootstrap\n'
    n=0
    while [ "$n" -lt 30 ]; do
      if has_table; then
        break
      fi
      n=$((n + 1))
      sleep 1
    done
    seed
  else
    warn "launchctl bootstrap failed (agent may already be loaded with an older plist)"
    warn "to (re)load run: launchctl bootout gui/$U_ID/com.erpx.local-api; launchctl bootstrap gui/$U_ID \"$PST\""
  fi
else
  printf 'NOT LOADED: install only. To start later run:\n'
  printf '  launchctl bootstrap gui/%s "%s"\n' "$U_ID" "$PST"
fi

printf 'DONE: ERPX Local installed under %s\n' "$DH"
printf '  config:  %s\n' "$CFG"
printf '  listen:  %s\n' "$LISTEN"
if [ -n "$LAN" ]; then
  if [ -n "$EXPIRY" ]; then
    printf '  LAN:     %s (sharing expires at unix %s)\n' "$LAN" "$EXPIRY"
  else
    printf '  LAN:     %s (no expiry)\n' "$LAN"
  fi
fi
printf '  logs:    %s/local-api.log, %s/local-api.error.log, %s/postgres.log\n' "$LOGD" "$LOGD" "$LOGD"
printf 'Stop agent:    launchctl bootout gui/%s/com.erpx.local-api\n' "$U_ID"
printf 'Stop database: pg_ctl -D "%s" stop\n' "$PGD"
