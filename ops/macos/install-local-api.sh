#!/usr/bin/env bash
set -euo pipefail

DH="$HOME/Library/Application Support/ERPX Local"
LABEL="com.erpx.local-api"
PST_DIR="$HOME/Library/LaunchAgents"
WEB=""
EXTRA_ENV=""
LISTEN="127.0.0.1:3320"
LAN=""
LAN_DAYS=""
DBPORT_RAW=""
READS=0
JOBS=1
BIN="/usr/local/bin/erpx-server"
LOAD=0
DRY=0
VER=0
SEEN=""
EXPIRY=""
UN="$(id -un)"
GN="$(id -gn)"
U_ID="$(id -u)"

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }
warn() { printf 'WARN: %s\n' "$*" >&2; }
xe() { printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g' -e 's/[\\&|]/\\&/g'; }
je() { printf '%s' "$1" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g'; }
sqesc() { printf '%s' "$1" | sed "s/'/''/g"; }
xml() { printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g'; }
adenv() {
  case "$2" in
    *=*) ;;
    *) die "$1 needs KEY=VALUE: $2" ;;
  esac
  ek="${2%%=*}"
  ev="${2#*=}"
  case "$ek" in
    ''|*[!A-Za-z0-9_]*|[0-9]*) die "$1 needs a valid environment key before '=': $2" ;;
  esac
  case "$ek" in
    HOME|LANG|LC_ALL|PATH) die "$1 must not override $ek (fixed by the plist template): $2" ;;
  esac
  case "$ev" in
    *$'\n'*|*$'\r'*|*$'\t'*) die "$1 value must not contain control characters: $ek" ;;
  esac
  if [ -n "$EXTRA_ENV" ]; then
    while IFS= read -r kv; do
      [ -n "$kv" ] || continue
      if [ "${kv%%=*}" = "$ek" ]; then
        die "duplicate environment key: $ek"
      fi
    done <<EOF
$EXTRA_ENV
EOF
  fi
  EXTRA_ENV="$EXTRA_ENV$2"$'\n'
}
dup() {
  case " $SEEN " in
    *" $1 "*) die "duplicate option: $1" ;;
  esac
  SEEN="$SEEN $1"
}
val() {
  case "$2" in
    '') die "$1 needs a value" ;;
    -*) die "$1 needs a value (got $2)" ;;
  esac
}
hexpw() {
  case "$1" in
    ''|*[!0-9a-fA-F]*) return 1 ;;
  esac
  [ "${#1}" = 64 ]
}
modep() {
  m="$(stat -c %a "$1" 2>/dev/null || true)"
  case "$m" in
    ''|*[!0-9]*) m="$(stat -f %Lp "$1" 2>/dev/null || true)" ;;
  esac
  printf '%s' "$m"
}
lintp() {
  if command -v plutil >/dev/null 2>&1; then
    plutil -lint "$1" >/dev/null 2>&1
  elif command -v python3 >/dev/null 2>&1; then
    python3 -c 'import plistlib,sys; plistlib.load(open(sys.argv[1],"rb"))' "$1" 2>/dev/null
  else
    return 2
  fi
}
lintr() {
  if command -v python3 >/dev/null 2>&1; then
    python3 -c 'import plistlib,sys; plistlib.loads(sys.stdin.buffer.read())' >/dev/null 2>&1
  else
    return 2
  fi
}
certok() {
  [ -s "$CRT" ] && [ -s "$KEY" ] || return 1
  a="$(openssl x509 -in "$CRT" -pubkey -noout 2>/dev/null)" || return 1
  b="$(openssl pkey -in "$KEY" -pubout 2>/dev/null)" || return 1
  [ -n "$a" ] && [ "$a" = "$b" ]
}
chkdh() {
  [ "$DH" != "$HOME" ] || die "--data-home must not be the home directory itself: $DH"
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
}
wait_ready() {
  n=0
  until psql -h "$SOCK" -p "$DBPORT" -U postgres -d postgres -tAc 'SELECT 1' >/dev/null 2>&1; do
    n=$((n + 1))
    [ "$n" -le 30 ] || die "owned cluster did not accept socket connections after 30s; see $LOGD/postgres.log"
    sleep 1
  done
}
vlogin() {
  PGPASSWORD="$2" psql -h 127.0.0.1 -p "$DBPORT" -U "$1" -d postgres -tAc 'SELECT 1' >/dev/null 2>&1
}

usage() {
  cat <<'EOF'
Usage: install-local-api.sh [options]
  --data-home PATH     Owned data home (default: ~/Library/Application Support/ERPX Local)
  --listen ADDR        Loopback listen address (default: 127.0.0.1:3320)
  --lan-listen IP:PORT Opt-in LAN sharing listen (private IPv4 only)
  --lan-days N         LAN sharing expiry in days (requires --lan-listen)
  --binary PATH        erpx-server binary (default: /usr/local/bin/erpx-server)
  --database-port N    Owned cluster port: 5432 (default) or ephemeral 49152-65535
  --read-databases     Also create separate control/holding read databases (4-DB setup)
  --jobs-roles         Also create jobs roles and databases-jobs.json in the data home (on by default)
  --label LABEL        LaunchAgent label (default: com.erpx.local-api)
  --plist-dir DIR      LaunchAgent plist directory (default: ~/Library/LaunchAgents)
  --web-bundle-dir DIR Web bundle root written as webBundleDir in private.json (optional)
  --scanner-env K=V    Extra plist environment variable (repeatable)
  --preview-env K=V    Extra plist environment variable (repeatable)
  --load               Bootstrap the LaunchAgent after installing
  --dry-run            Print planned actions and rendered plist; change nothing
  --verify             Read-only checks of an existing install; change nothing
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
    ''|*[!0-9]*|0?*) return 1 ;;
  esac
  [ "${#1}" -le 5 ] || return 1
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
    nc -z -w 2 127.0.0.1 "$DBPORT" >/dev/null 2>&1
  else
    (exec 3<>"/dev/tcp/127.0.0.1/$DBPORT") 2>/dev/null
  fi
}

agent_loaded() {
  command -v launchctl >/dev/null 2>&1 || return 1
  launchctl print "gui/$U_ID/$LABEL" >/dev/null 2>&1
}
pex() {
  if command -v plutil >/dev/null 2>&1; then
    plutil -extract "$2" raw "$1" 2>/dev/null
  elif command -v python3 >/dev/null 2>&1; then
    python3 -c 'import plistlib,sys
v=plistlib.load(open(sys.argv[1],"rb"))
for k in sys.argv[2].split("."):
    v=v[int(k)] if k.isdigit() else v[k]
print(v)' "$1" "$2" 2>/dev/null
  else
    return 1
  fi
}
pown() {
  [ -f "$PST" ] && [ ! -L "$PST" ] || return 1
  lintp "$PST" >/dev/null 2>&1 || return 1
  [ "$(pex "$PST" Label || true)" = "$LABEL" ] || return 1
  [ "$(pex "$PST" ProgramArguments.0 || true)" = "$BIN" ] || return 1
  [ "$(pex "$PST" ProgramArguments.1 || true)" = "local-api" ] || return 1
  [ "$(pex "$PST" ProgramArguments.2 || true)" = "--local-config" ] || return 1
  [ "$(pex "$PST" ProgramArguments.3 || true)" = "$CFG" ] || return 1
  [ "$(pex "$PST" WorkingDirectory || true)" = "$DH" ] || return 1
}
lown() {
  command -v launchctl >/dev/null 2>&1 || return 1
  lout="$(launchctl print "gui/$U_ID/$LABEL" 2>/dev/null)" || return 1
  lpath="$(printf '%s\n' "$lout" | sed -n 's/^[[:space:]]*path = //p' | head -n 1)" || true
  [ "$lpath" = "$PST" ] || return 1
  lprog="$(printf '%s\n' "$lout" | sed -n 's/^[[:space:]]*program = //p' | head -n 1)" || true
  [ "$lprog" = "$BIN" ] || return 1
  printf '%s\n' "$lout" | sed 's/^[[:space:]]*//' | grep -Fxq -- "--local-config" || return 1
  printf '%s\n' "$lout" | sed 's/^[[:space:]]*//' | grep -Fxq -- "$CFG" || return 1
}

render() {
  out="$(sed -e "s|__LABEL__|$(xe "$LABEL")|g" \
      -e "s|/Users/fluke|$(xe "$HOME")|g" \
      -e "s|>fluke<|>$(xe "$UN")<|g" \
      -e "s|>staff<|>$(xe "$GN")<|g" \
      -e "s|/var/lib/erpx-local/private.json|$(xe "$CFG")|g" \
      -e "s|/var/lib/erpx-local/logs/local-api\.error\.log|$(xe "$LOGD/local-api.error.log")|g" \
      -e "s|/var/lib/erpx-local/logs/local-api\.log|$(xe "$LOGD/local-api.log")|g" \
      -e "s|/var/lib/erpx-local|$(xe "$DH")|g" \
      -e "s|/usr/local/bin/erpx-server|$(xe "$BIN")|g" "$TPL")"
  if [ -z "$EXTRA_ENV" ]; then
    printf '%s\n' "$out"
    return
  fi
  extra=""
  while IFS= read -r kv; do
    [ -n "$kv" ] || continue
    extra="${extra}    <key>$(xml "${kv%%=*}")</key><string>$(xml "${kv#*=}")</string>
"
  done <<EOF
$EXTRA_ENV
EOF
  ins=0
  printf '%s\n' "$out" | while IFS= read -r ln || [ -n "$ln" ]; do
    if [ "$ins" = 0 ] && [ "$ln" = "  </dict>" ]; then
      printf '%s' "$extra"
      ins=1
    fi
    printf '%s\n' "$ln"
  done
}

has_table() {
  local t=""
  t="$(psql -h "$SOCK" -p "$DBPORT" -U postgres -d "$CTL_DB" -tAc "SELECT 1 FROM information_schema.tables WHERE table_name='holding_bindings'" 2>/dev/null || true)"
  [ "$t" = "1" ]
}

seed() {
  if ! has_table; then
    printf 'DEFERRED: holding_bindings table absent in %s (server applies Control migrations at first start); re-run after first start to seed\n' "$CTL_DB"
    return 0
  fi
  psql -h "$SOCK" -p "$DBPORT" -U postgres -d "$CTL_DB" -v ON_ERROR_STOP=1 -c "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES('h001','local','Local','HOLDING_H001_DB','HOLDING_H001_READ_DB','HOLDING_H001_FILES','active') ON CONFLICT(holding_id) DO NOTHING"
  printf 'SEEDED: holding_bindings h001/local in %s (idempotent)\n' "$CTL_DB"
}

has_mig() {
  local t=""
  t="$(psql -h "$SOCK" -p "$DBPORT" -U postgres -d "$1" -tAc "SELECT 1 FROM information_schema.tables WHERE table_name='erpx_migrations'" 2>/dev/null || true)"
  [ "$t" = "1" ]
}

grant_jobs() {
  psql -h "$SOCK" -p "$DBPORT" -U postgres -d postgres -v ON_ERROR_STOP=1 -c "GRANT CONNECT ON DATABASE \"$1\" TO \"$2\"" >/dev/null
  if ! has_mig "$1"; then
    printf 'DEFERRED: jobs schema grants on %s for %s (erpx_migrations absent; granted after first server start and on re-run)\n' "$1" "$2"
    return 0
  fi
  {
    printf 'GRANT USAGE ON SCHEMA public TO "%s";\n' "$2"
    printf 'GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA public TO "%s";\n' "$2"
    printf 'GRANT USAGE,SELECT ON ALL SEQUENCES IN SCHEMA public TO "%s";\n' "$2"
    printf 'GRANT SELECT ON erpx_migrations TO "%s";\n' "$2"
  } | psql -h "$SOCK" -p "$DBPORT" -U postgres -d "$1" -v ON_ERROR_STOP=1 >/dev/null
  printf 'GRANTED: jobs grants for %s on %s (CONNECT, USAGE, DML on tables/sequences, SELECT erpx_migrations)\n' "$2" "$1"
}

grant_jobs_all() {
  [ "$JOBS" = 1 ] || return 0
  grant_jobs "$CTL_DB" "$CTL_JOBS_ROLE"
  grant_jobs "$HLD_DB" "$HLD_JOBS_ROLE"
  if [ "$RC" = 1 ]; then
    grant_jobs "$CTL_READ_DB" "$CTL_READ_JOBS_ROLE"
  fi
  if [ "$RH" = 1 ]; then
    grant_jobs "$HLD_READ_DB" "$HLD_READ_JOBS_ROLE"
  fi
}

mkrole() {
  local found="" sql=""
  found="$(psql -h "$SOCK" -p "$DBPORT" -U postgres -d postgres -tAc "SELECT 1 FROM pg_roles WHERE rolname='$(sqesc "$1")'")"
  if [ "$found" = "1" ]; then
    printf 'SKIPPED: role %s exists\n' "$1"
    return 0
  fi
  sql="CREATE ROLE \"$1\" LOGIN NOCREATEDB NOCREATEROLE PASSWORD '$(sqesc "$2")';"
  printf '%s\n' "$sql" | psql -h "$SOCK" -p "$DBPORT" -U postgres -d postgres -v ON_ERROR_STOP=1
  printf 'CREATED: role %s (NOCREATEDB NOCREATEROLE)\n' "$1"
}

mkdb() {
  local found="" own=""
  found="$(psql -h "$SOCK" -p "$DBPORT" -U postgres -d postgres -tAc "SELECT 1 FROM pg_database WHERE datname='$(sqesc "$1")'")"
  if [ "$found" = "1" ]; then
    printf 'SKIPPED: database %s exists\n' "$1"
  else
    createdb -h "$SOCK" -p "$DBPORT" -U postgres -O "$2" "$1"
    printf 'CREATED: database %s OWNER %s\n' "$1" "$2"
  fi
  own="$(psql -h "$SOCK" -p "$DBPORT" -U postgres -d postgres -tAc "SELECT r.rolname FROM pg_database d JOIN pg_roles r ON r.oid=d.datdba WHERE d.datname='$(sqesc "$1")'")"
  if [ "$own" != "$2" ]; then
    die "database $1 is owned by ${own:-a missing role}, expected $2; fix ownership manually (ALTER DATABASE \"$1\" OWNER TO \"$2\") before re-running"
  fi
}

while [ $# -gt 0 ]; do
  case "$1" in
    --data-home) dup "$1"; val "$1" "${2:-}"; DH="$2"; shift 2 ;;
    --listen) dup "$1"; val "$1" "${2:-}"; LISTEN="$2"; shift 2 ;;
    --lan-listen) dup "$1"; val "$1" "${2:-}"; LAN="$2"; shift 2 ;;
    --lan-days) dup "$1"; val "$1" "${2:-}"; LAN_DAYS="$2"; shift 2 ;;
    --database-port) dup "$1"; val "$1" "${2:-}"; DBPORT_RAW="$2"; shift 2 ;;
    --read-databases) dup "$1"; READS=1; shift ;;
    --jobs-roles) dup "$1"; JOBS=1; shift ;;
    --label) dup "$1"; val "$1" "${2:-}"; LABEL="$2"; shift 2 ;;
    --plist-dir) dup "$1"; val "$1" "${2:-}"; PST_DIR="$2"; shift 2 ;;
    --web-bundle-dir) dup "$1"; val "$1" "${2:-}"; WEB="$2"; shift 2 ;;
    --scanner-env) val "$1" "${2:-}"; adenv "$1" "$2"; shift 2 ;;
    --preview-env) val "$1" "${2:-}"; adenv "$1" "$2"; shift 2 ;;
    --binary) dup "$1"; val "$1" "${2:-}"; BIN="$2"; shift 2 ;;
    --load) dup "$1"; LOAD=1; shift ;;
    --dry-run) dup "$1"; DRY=1; shift ;;
    --verify) dup "$1"; VER=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown argument: $1 (try --help)" ;;
  esac
done
if [ "$VER" = 1 ] && [ "$LOAD" = 1 ]; then
  die "--verify cannot be combined with --load (verify changes nothing)"
fi
if [ "$VER" = 1 ] && [ "$DRY" = 1 ]; then
  die "--verify cannot be combined with --dry-run (both are read-only; pick --verify to check an install)"
fi

osname="$(uname -s)"
if [ "$osname" != "Darwin" ]; then
  if [ "$DRY" = 1 ] || [ "$VER" = 1 ]; then
    printf 'WARN: host is %s, not Darwin; read-only modes only here, a real install still requires macOS\n' "$osname"
    if [ "$DRY" = 1 ]; then
      printf 'DRY-RUN: WARN host is %s, not Darwin (real install would abort)\n' "$osname"
    fi
  else
    die "macOS only (uname: $osname)"
  fi
fi
if [ -n "${ERPX_DEV_WORKSPACE_KEY:-}" ]; then
  if [ "$DRY" = 1 ] || [ "$VER" = 1 ]; then
    printf 'WARN: ERPX_DEV_WORKSPACE_KEY is set; read-only modes change nothing, a real install would abort\n'
  else
    die "ERPX_DEV_WORKSPACE_KEY is set; never run the Local installer inside a dev workspace"
  fi
fi
case "$DH" in
  /*) ;;
  *) die "--data-home must be an absolute path: $DH" ;;
esac
case "$DH" in
  *$'\n'*|*$'\r'*|*$'\t'*) die "--data-home must not contain control characters" ;;
esac
while [ "$DH" != "/" ] && [ "${DH%/}" != "$DH" ]; do
  DH="${DH%/}"
done
case "$DH" in
  *//*) die "--data-home must not contain empty path components: $DH" ;;
esac
chkdh
dh_link=0
if [ -L "$DH" ]; then
  dh_link=1
fi
rp="$DH"
suffix=""
while [ ! -d "$rp" ]; do
  suffix="/${rp##*/}$suffix"
  rp="${rp%/*}"
  if [ -z "$rp" ]; then
    rp="/"
  fi
done
phys="$(CDPATH= cd -- "$rp" 2>/dev/null && pwd -P || true)"
if [ -n "$phys" ]; then
  if [ -z "$suffix" ]; then
    cand="$phys"
  elif [ "$phys" = "/" ]; then
    cand="$suffix"
  else
    cand="$phys$suffix"
  fi
  if [ "$cand" != "$DH" ]; then
    saved="$DH"
    DH="$cand"
    chkdh
    DH="$saved"
  fi
fi
case "$BIN" in
  /*) ;;
  *) die "--binary must be an absolute path: $BIN" ;;
esac
case "$BIN" in
  *$'\n'*|*$'\r'*|*$'\t'*) die "--binary must not contain control characters" ;;
esac
case "$LABEL" in
  ''|*[!A-Za-z0-9._-]*|.*|-*|*'.'|*-)
    die "--label must be a safe launchd label ([A-Za-z0-9._-], no path separators or whitespace): $LABEL" ;;
esac
[ "${#LABEL}" -le 249 ] || die "--label is too long for a plist filename: $LABEL"
case "$PST_DIR" in
  /*) ;;
  *) die "--plist-dir must be an absolute path: $PST_DIR" ;;
esac
case "$PST_DIR" in
  *$'\n'*|*$'\r'*|*$'\t'*) die "--plist-dir must not contain control characters" ;;
esac
while [ "$PST_DIR" != "/" ] && [ "${PST_DIR%/}" != "$PST_DIR" ]; do
  PST_DIR="${PST_DIR%/}"
done
if [ -n "$WEB" ]; then
  case "$WEB" in
    /*) ;;
    *) die "--web-bundle-dir must be an absolute path: $WEB" ;;
  esac
  case "$WEB" in
    *$'\n'*|*$'\r'*|*$'\t'*) die "--web-bundle-dir must not contain control characters" ;;
  esac
  while [ "$WEB" != "/" ] && [ "${WEB%/}" != "$WEB" ]; do
    WEB="${WEB%/}"
  done
fi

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
  case "$LAN_IP" in
    .*|*.|*..*) die "--lan-listen must be an IPv4 address with four non-empty octets: $LAN" ;;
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
    case "$oval" in
      0?*) die "--lan-listen IPv4 octet must not have a leading zero: $LAN" ;;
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

if [ -n "$DBPORT_RAW" ]; then
  case "$DBPORT_RAW" in
    ''|*[!0-9]*|0?*) die "--database-port must be a port number without leading zeros: $DBPORT_RAW" ;;
  esac
  [ "${#DBPORT_RAW}" -le 5 ] || die "--database-port must be between 1 and 65535: $DBPORT_RAW"
  if [ "$DBPORT_RAW" -lt 1 ] || [ "$DBPORT_RAW" -gt 65535 ]; then
    die "--database-port must be between 1 and 65535: $DBPORT_RAW"
  fi
  if [ "$DBPORT_RAW" != "5432" ] && { [ "$DBPORT_RAW" -lt 49152 ] || [ "$DBPORT_RAW" -gt 65535 ]; }; then
    die "--database-port must be 5432 or an ephemeral port (49152-65535): $DBPORT_RAW"
  fi
  [ "$DBPORT_RAW" != "$PORT" ] || die "--database-port must differ from --listen port: $DBPORT_RAW"
  if [ -n "$LAN" ]; then
    [ "$DBPORT_RAW" != "$LAN_PORT" ] || die "--database-port must differ from --lan-listen port: $DBPORT_RAW"
  fi
fi

PGD="$DH/pgdata"
SOCK="$DH/pg-socket"
LOGD="$DH/logs"
CFG="$DH/private.json"
SEC="$DH/secrets.env"
MARK="$DH/.erpx-local-cluster"
CRT="$DH/lan.crt"
KEY="$DH/lan.key"
PST="$PST_DIR/$LABEL.plist"
CTL_DB="erpx_local_control"
HLD_DB="erpx_local_holding"
CTL_ROLE="${CTL_DB}_app"
HLD_ROLE="${HLD_DB}_app"
CTL_READ_DB="erpx_local_control_read"
HLD_READ_DB="erpx_local_holding_read"
CTL_READ_ROLE="${CTL_READ_DB}_app"
HLD_READ_ROLE="${HLD_READ_DB}_app"
CTL_JOBS_ROLE="${CTL_DB}_jobs"
HLD_JOBS_ROLE="${HLD_DB}_jobs"
CTL_READ_JOBS_ROLE="${CTL_READ_DB}_jobs"
HLD_READ_JOBS_ROLE="${HLD_READ_DB}_jobs"
JMAN="$DH/databases-jobs.json"
CLI="$DH/client.json"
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
have_jman=0
if [ -f "$JMAN" ]; then
  have_jman=1
fi
have_cli=0
if [ -f "$CLI" ]; then
  have_cli=1
fi

dh_busy=0
if [ -d "$DH" ]; then
  for e in $(ls -A "$DH" 2>/dev/null || true); do
    case "$e" in
      logs|pg-socket|pgdata|secrets.env|private.json|.erpx-local-cluster|lan.crt|lan.key|web-bundle|databases-jobs.json|client.json) ;;
      *) dh_busy=1 ;;
    esac
  done
fi

web_bad=0
web_adopted=0
if [ -e "$DH/web-bundle" ] || [ -L "$DH/web-bundle" ]; then
  if [ -d "$DH/web-bundle" ] && [ ! -L "$DH/web-bundle" ]; then
    if [ -z "$WEB" ] && [ "$have_cfg" = 0 ]; then
      WEB="$DH/web-bundle"
      web_adopted=1
    fi
  else
    web_bad=1
  fi
fi

cfg_listen=""
cfg_lan=""
cfg_web=""
web_mismatch=0
cfg_mismatch=0
lan_mismatch=0
cfg_dbport_field=""
cfg_has_dbport=0
cfg_rc=0
cfg_rh=0
cfg_dbport_eff="5432"
pgport_eff=""
DBPORT="5432"
dbport_mismatch=0
reads_mismatch=0
RC=0
RH=0
if [ "$have_cfg" = 1 ]; then
  cfg_listen="$(sed -n 's/.*"listen": *"\([^"]*\)".*/\1/p' "$CFG" 2>/dev/null | head -n 1)"
  cfg_lan="$(sed -n 's/.*"lanListen": *"\([^"]*\)".*/\1/p' "$CFG" 2>/dev/null | head -n 1)"
  cfg_web="$(sed -n 's/.*"webBundleDir": *"\([^"]*\)".*/\1/p' "$CFG" 2>/dev/null | head -n 1)"
  if grep -q '"databasePort"' "$CFG" 2>/dev/null; then
    cfg_has_dbport=1
  fi
  cfg_dbport_field="$(sed -n 's/.*"databasePort": *\([0-9][0-9]*\).*/\1/p' "$CFG" 2>/dev/null | head -n 1)"
  if grep -q '"controlReadDatabase"' "$CFG" 2>/dev/null; then
    cfg_rc=1
  fi
  if grep -q '"holdingReadDatabase"' "$CFG" 2>/dev/null; then
    cfg_rh=1
  fi
  if [ "$cfg_listen" != "$LISTEN" ]; then
    cfg_mismatch=1
  fi
  if [ -n "$LAN" ]; then
    if ! grep -q '"lanSharing": *true' "$CFG" 2>/dev/null; then
      lan_mismatch=1
    fi
    if [ "$cfg_lan" != "$LAN" ]; then
      lan_mismatch=1
    fi
  fi
fi

cfg_dbport_eff="5432"
if [ "$cfg_has_dbport" = 1 ] && [ -n "$cfg_dbport_field" ]; then
  cfg_dbport_eff="$cfg_dbport_field"
elif [ "$have_cfg" = 1 ]; then
  urlport="$(sed -n 's|.*@127\.0\.0\.1:\([0-9][0-9]*\)/erpx_local_control.*|\1|p' "$CFG" 2>/dev/null | head -n 1)"
  if [ -n "$urlport" ]; then
    cfg_dbport_eff="$urlport"
  fi
fi
pgport_eff=""
if [ "$have_pgd" = 1 ]; then
  pgport_raw="$(sed -n 's/^port[[:space:]]*=[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$PGD/postgresql.conf" 2>/dev/null | tail -n 1)"
  pgport_eff="${pgport_raw:-5432}"
fi
if [ "$have_cfg" = 1 ]; then
  DBPORT="$cfg_dbport_eff"
elif [ -n "$pgport_eff" ]; then
  DBPORT="$pgport_eff"
elif [ -n "$DBPORT_RAW" ]; then
  DBPORT="$DBPORT_RAW"
else
  DBPORT="5432"
fi
export PGPORT="$DBPORT"
dbport_mismatch=0
if [ -n "$DBPORT_RAW" ] && [ "$DBPORT_RAW" != "$DBPORT" ]; then
  dbport_mismatch=1
fi
if [ "$cfg_has_dbport" = 1 ] && [ -z "$cfg_dbport_field" ]; then
  dbport_mismatch=1
fi
if [ "$have_cfg" = 1 ]; then
  RC="$cfg_rc"
  RH="$cfg_rh"
else
  RC="$READS"
  RH="$READS"
fi
reads_mismatch=0
if [ "$READS" = 1 ] && [ "$have_cfg" = 1 ] && { [ "$cfg_rc" = 0 ] || [ "$cfg_rh" = 0 ]; }; then
  reads_mismatch=1
fi
if [ -n "$WEB" ] && [ "$have_cfg" = 1 ] && [ "$cfg_web" != "$(je "$WEB")" ]; then
  web_mismatch=1
fi
web_orphan=0
if [ "$have_cfg" = 1 ] && [ -z "$cfg_web" ] && [ -z "$WEB" ] && [ -d "$DH/web-bundle" ] && [ ! -L "$DH/web-bundle" ]; then
  web_orphan=1
fi
dbport_collision=0
if [ "$DBPORT" = "$PORT" ]; then
  dbport_collision=1
fi
if [ -n "$LAN" ] && [ "$DBPORT" = "$LAN_PORT" ]; then
  dbport_collision=1
fi
emit_dbport=0
if [ -n "$DBPORT_RAW" ] || [ "$DBPORT" != "5432" ] || { [ "$have_mark" = 1 ] && [ "$have_pgd" = 1 ]; }; then
  emit_dbport=1
fi

if [ "$VER" = 1 ]; then
  vf=0
  vok() { printf 'OK: %s\n' "$1"; }
  vbad() { printf 'FAIL: %s\n' "$1"; vf=$((vf + 1)); }
  vwarn() { printf 'WARN: %s\n' "$1"; }
  chkplist() {
    if [ ! -f "$2" ]; then
      vbad "$1 plist missing: $2"
      return 0
    fi
    vok "$1 plist exists: $2"
    lrc=0
    lintp "$2" || lrc=$?
    if [ "$lrc" = 0 ]; then
      vok "$1 plist parses"
    elif [ "$lrc" = 1 ]; then
      vbad "$1 plist does not parse: $2"
    else
      vwarn "$1 plist not linted (no plutil/python3 on PATH)"
    fi
    ph=0
    if grep -qF '/var/lib/erpx-local' "$2"; then
      ph=1
    fi
    if ! grep -qF "<key>HOME</key><string>$(xe "$HOME")</string>" "$2"; then
      ph=1
    fi
    if grep -qF '__LABEL__' "$2"; then
      ph=1
    fi
    if [ "$ph" = 0 ]; then
      vok "$1 plist has no unsubstituted template placeholders"
    else
      vbad "$1 plist contains unsubstituted template placeholders: $2"
    fi
    if grep -qF "$3" "$2"; then
      vok "$1 plist references $3"
    else
      vbad "$1 plist does not reference expected path $3"
    fi
  }
  printf 'VERIFY: read-only checks for data home %s (nothing will be changed)\n' "$DH"
  if [ -d "$DH" ]; then
    vok "data home exists: $DH"
    dm="$(modep "$DH")"
    if [ "$dm" = "700" ]; then
      vok "data home mode 0700"
    else
      vbad "data home mode is ${dm:-unknown}, expected 0700"
    fi
  else
    vbad "data home missing: $DH"
  fi
  if [ "$dh_link" = 1 ]; then
    vbad "data home is a symlink: $DH"
  else
    vok "data home is not a symlink"
  fi
  if [ "$dh_busy" = 1 ] && [ "$have_mark" = 0 ] && [ "$have_cfg" = 0 ] && [ "$have_sec" = 0 ] && [ "$have_pgd" = 0 ] && [ "$have_crt" = 0 ]; then
    vbad "data home contains entries that are not ERPX Local files; the installer would refuse it"
  else
    vok "data home has no unrelated top-level entries (or is an ERPX Local install)"
  fi
  if [ "$dbport_collision" = 1 ]; then
    vbad "effective database port $DBPORT collides with a requested listen port (listen $LISTEN); database and api must bind different ports"
  fi
  if [ "$have_mark" = 0 ] && busy; then
    vbad "127.0.0.1:$DBPORT already accepts connections and no ERPX Local marker exists; a non-Local cluster owns the effective database port"
  fi
  if [ -f "$MARK" ]; then
    vok "cluster marker exists: $MARK"
  else
    vbad "cluster marker missing: $MARK"
  fi
  if [ -f "$PGD/PG_VERSION" ]; then
    if [ "$have_mark" = 1 ]; then
      vok "owned cluster data exists: $PGD"
    else
      vbad "cluster data exists at $PGD without ERPX Local marker $MARK; PG_VERSION alone is not ownership and the installer would refuse to adopt it"
    fi
  else
    vbad "owned cluster data missing: $PGD/PG_VERSION"
  fi
  if [ -f "$SEC" ]; then
    vok "secrets file exists: $SEC"
    sm="$(modep "$SEC")"
    if [ "$sm" = "600" ]; then
      vok "secrets file mode 0600"
    else
      vbad "secrets file mode is ${sm:-unknown}, expected 0600"
    fi
    sp="$(sed -n 's/^ERPX_LOCAL_CONTROL_PASSWORD=//p' "$SEC" | head -n 1)"
    hp="$(sed -n 's/^ERPX_LOCAL_HOLDING_PASSWORD=//p' "$SEC" | head -n 1)"
    if hexpw "$sp"; then
      vok "control password shape in $SEC (64 hex, value not printed)"
    else
      vbad "control password missing or malformed in $SEC"
    fi
    if hexpw "$hp"; then
      vok "holding password shape in $SEC (64 hex, value not printed)"
    else
      vbad "holding password missing or malformed in $SEC"
    fi
    if [ "$cfg_rc" = 1 ]; then
      crp="$(sed -n 's/^ERPX_LOCAL_CONTROL_READ_PASSWORD=//p' "$SEC" | head -n 1)"
      if hexpw "$crp"; then
        vok "control-read password shape in $SEC (64 hex, value not printed)"
      else
        vbad "control-read password missing or malformed in $SEC"
      fi
    fi
    if [ "$cfg_rh" = 1 ]; then
      hrp="$(sed -n 's/^ERPX_LOCAL_HOLDING_READ_PASSWORD=//p' "$SEC" | head -n 1)"
      if hexpw "$hrp"; then
        vok "holding-read password shape in $SEC (64 hex, value not printed)"
      else
        vbad "holding-read password missing or malformed in $SEC"
      fi
    fi
    if [ "$JOBS" = 1 ]; then
      cjp="$(sed -n 's/^ERPX_LOCAL_CONTROL_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
      if hexpw "$cjp"; then
        vok "control-jobs password shape in $SEC (64 hex, value not printed)"
      else
        vbad "control-jobs password missing or malformed in $SEC"
      fi
      hjp="$(sed -n 's/^ERPX_LOCAL_HOLDING_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
      if hexpw "$hjp"; then
        vok "holding-jobs password shape in $SEC (64 hex, value not printed)"
      else
        vbad "holding-jobs password missing or malformed in $SEC"
      fi
      if [ "$cfg_rc" = 1 ]; then
        crjp="$(sed -n 's/^ERPX_LOCAL_CONTROL_READ_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
        if hexpw "$crjp"; then
          vok "control-read-jobs password shape in $SEC (64 hex, value not printed)"
        else
          vbad "control-read-jobs password missing or malformed in $SEC"
        fi
      fi
      if [ "$cfg_rh" = 1 ]; then
        hrjp="$(sed -n 's/^ERPX_LOCAL_HOLDING_READ_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
        if hexpw "$hrjp"; then
          vok "holding-read-jobs password shape in $SEC (64 hex, value not printed)"
        else
          vbad "holding-read-jobs password missing or malformed in $SEC"
        fi
      fi
    fi
  else
    vbad "secrets file missing: $SEC"
  fi
  if [ -f "$CFG" ]; then
    vok "config exists: $CFG"
    cm="$(modep "$CFG")"
    if [ "$cm" = "600" ]; then
      vok "config mode 0600"
    else
      vbad "config mode is ${cm:-unknown}, expected 0600"
    fi
    if [ "$cfg_listen" = "$LISTEN" ]; then
      vok "config listen matches requested: $LISTEN"
    else
      vbad "config listen is ${cfg_listen:-missing}, requested $LISTEN"
    fi
    if grep -qF "\"dataHome\": \"$(je "$DH")\"" "$CFG"; then
      vok "config dataHome matches data home"
    else
      vbad "config dataHome does not match $DH"
    fi
    if grep -qF "@127.0.0.1:${cfg_dbport_eff}/${CTL_DB}" "$CFG" && grep -qF "@127.0.0.1:${cfg_dbport_eff}/${HLD_DB}" "$CFG"; then
      vok "config database URLs target the owned loopback databases (passwords not printed)"
    else
      vbad "config database URLs do not match the expected erpx_local_* loopback shape"
    fi
    if [ "$cfg_has_dbport" = 1 ] && [ -z "$cfg_dbport_field" ]; then
      vbad "config databasePort is missing or not a number in $CFG"
    fi
    if [ "$cfg_has_dbport" = 0 ] && [ "$have_cfg" = 1 ] && [ "$cfg_dbport_eff" != "5432" ]; then
      vbad "config databasePort is absent but database URLs use port $cfg_dbport_eff; the server requires an explicit databasePort for ephemeral ports"
    fi
    if [ -n "$DBPORT_RAW" ] && [ "$DBPORT_RAW" != "$cfg_dbport_eff" ]; then
      vbad "config database port is $cfg_dbport_eff, requested $DBPORT_RAW"
    fi
    if [ "$have_pgd" = 1 ] && [ "$pgport_eff" != "$cfg_dbport_eff" ]; then
      vbad "owned cluster port in $PGD/postgresql.conf is $pgport_eff, config port is $cfg_dbport_eff"
    fi
    if [ "$cfg_rc" = 1 ]; then
      if grep -qF "@127.0.0.1:${cfg_dbport_eff}/${CTL_READ_DB}" "$CFG"; then
        vok "config controlReadDatabase URL targets the owned loopback read database (password not printed)"
      else
        vbad "config controlReadDatabase URL does not match the expected erpx_local_control_read loopback shape on port $cfg_dbport_eff"
      fi
    fi
    if [ "$cfg_rh" = 1 ]; then
      if grep -qF "@127.0.0.1:${cfg_dbport_eff}/${HLD_READ_DB}" "$CFG"; then
        vok "config holdingReadDatabase URL targets the owned loopback read database (password not printed)"
      else
        vbad "config holdingReadDatabase URL does not match the expected erpx_local_holding_read loopback shape on port $cfg_dbport_eff"
      fi
    fi
    if [ "$READS" = 1 ]; then
      if [ "$cfg_rc" = 0 ]; then
        vbad "config has no controlReadDatabase but --read-databases was requested"
      fi
      if [ "$cfg_rh" = 0 ]; then
        vbad "config has no holdingReadDatabase but --read-databases was requested"
      fi
    elif [ "$cfg_rc" = 1 ] || [ "$cfg_rh" = 1 ]; then
      vwarn "config enables read databases but no --read-databases was given to compare"
    fi
    if [ -n "$WEB" ]; then
      if [ "$cfg_web" = "$(je "$WEB")" ]; then
        vok "config webBundleDir matches requested: $WEB"
      else
        vbad "config webBundleDir is ${cfg_web:-missing}, requested $WEB"
      fi
    elif [ -n "$cfg_web" ]; then
      vwarn "config sets webBundleDir but no --web-bundle-dir was given to compare"
    fi
    if [ -n "$cfg_web" ]; then
      if [ -d "$cfg_web" ] && [ ! -L "$cfg_web" ]; then
        vok "config webBundleDir is an existing non-symlink directory: $cfg_web"
      else
        vbad "config webBundleDir is not an existing non-symlink directory: $cfg_web"
      fi
    fi
    if grep -q '"lanSharing": *true' "$CFG"; then
      vok "config enables LAN sharing"
      if [ -n "$LAN" ]; then
        if [ "$cfg_lan" = "$LAN" ]; then
          vok "config lanListen matches requested: $LAN"
        else
          vbad "config lanListen is ${cfg_lan:-missing}, requested $LAN"
        fi
      else
        vwarn "config enables LAN sharing but no --lan-listen was given to compare"
      fi
      if grep -qF "\"lanTlsCert\": \"$(je "$CRT")\"" "$CFG" && grep -qF "\"lanTlsKey\": \"$(je "$KEY")\"" "$CFG"; then
        vok "config LAN cert/key paths match data home"
      else
        vbad "config LAN cert/key paths do not match $CRT and $KEY"
      fi
      if [ -f "$CRT" ] && [ -f "$KEY" ]; then
        if command -v openssl >/dev/null 2>&1; then
          if certok; then
            vok "LAN cert/key pair matches"
            printf 'OK: LAN cert SHA-256 fingerprint: %s\n' "$(openssl x509 -in "$CRT" -outform DER | openssl dgst -sha256 | sed 's/^.*= //')"
          else
            vbad "LAN cert/key pair is corrupt or mismatched under $DH"
          fi
        else
          vwarn "openssl missing; LAN cert/key pair not validated"
        fi
      else
        vbad "config enables LAN sharing but cert/key files are missing under $DH"
      fi
    else
      vok "config does not enable LAN sharing"
      if [ -n "$LAN" ]; then
        vbad "config has no lanSharing but --lan-listen $LAN was requested"
      fi
      if [ -f "$CRT" ] || [ -f "$KEY" ]; then
        vwarn "leftover LAN cert/key files are not referenced by $CFG"
      fi
    fi
  else
    vbad "config missing: $CFG"
  fi
  if [ -f "$CLI" ]; then
    vok "client config exists: $CLI"
    cm="$(modep "$CLI")"
    if [ "$cm" = "600" ]; then
      vok "client config mode 0600"
    else
      vbad "client config mode is ${cm:-unknown}, expected 0600"
    fi
    cli_ver=0
    if command -v python3 >/dev/null 2>&1; then
      if python3 -c 'import json,sys
def _hook(pairs):
    d={}
    for k,v in pairs:
        if k in d: raise ValueError(k)
        d[k]=v
    return d
d=json.load(open(sys.argv[1],encoding="utf-8"),object_pairs_hook=_hook); sys.exit(0 if type(d.get("version")) is int and d.get("version") == 1 else 1)' "$CLI" 2>/dev/null; then
        cli_ver=1
      fi
    elif grep -Eq '"version"[[:space:]]*:[[:space:]]*1([^0-9.]|$)' "$CLI"; then
      cli_ver=1
    fi
    if [ "$cli_ver" = 1 ]; then
      vok "client config version 1"
    else
      vbad "client config has no version 1: $CLI"
    fi
    cli_base="$(sed -n 's/.*"baseUrl": *"\([^"]*\)".*/\1/p' "$CLI" 2>/dev/null | head -n 1)"
    if [ "$cli_base" = "http://$cfg_listen" ]; then
      vok "client config baseUrl matches config listen: $cli_base"
    else
      vbad "client config baseUrl is ${cli_base:-missing}, expected http://$cfg_listen"
    fi
    if grep -q '"holdingSlug": *"local"' "$CLI"; then
      vok "client config holdingSlug is local"
    else
      vbad "client config holdingSlug is not local: $CLI"
    fi
  else
    vbad "client config missing: $CLI (run the installer to write it)"
  fi
  chkplist "api" "$PST" "<string>$(xe "$CFG")</string>"
  if [ -f "$PST" ]; then
    if grep -qF "<key>Label</key><string>$LABEL</string>" "$PST"; then
      vok "api plist label matches requested: $LABEL"
    else
      vbad "api plist label is not $LABEL: $PST"
    fi
    if [ "$(pex "$PST" ProgramArguments.0 || true)" = "$BIN" ]; then
      vok "api plist binary matches requested: $BIN"
    else
      vbad "api plist binary does not match requested $BIN: $PST (installer would refuse to replace it)"
    fi
    if [ "$(pex "$PST" ProgramArguments.3 || true)" = "$CFG" ]; then
      vok "api plist config path matches data home: $CFG"
    else
      vbad "api plist config path does not match $CFG: $PST (installer would refuse to replace it)"
    fi
    if [ "$(pex "$PST" WorkingDirectory || true)" = "$DH" ]; then
      vok "api plist working directory matches data home: $DH"
    else
      vbad "api plist working directory does not match $DH: $PST (installer would refuse to replace it)"
    fi
    if [ -L "$PST" ]; then
      vbad "api plist is a symlink: $PST (installer would refuse to replace it)"
    fi
  fi
  if agent_loaded; then
    if lown; then
      vok "loaded agent gui/$U_ID/$LABEL matches this install (plist $PST, binary $BIN, data home $DH)"
    else
      vbad "loaded agent gui/$U_ID/$LABEL does not match this install (plist $PST, binary $BIN, data home $DH); installer would refuse to bootout it"
    fi
  fi
  if [ -f "$PGD/postmaster.pid" ]; then
    if command -v psql >/dev/null 2>&1; then
      if psql -h "$SOCK" -p "$DBPORT" -U postgres -d postgres -tAc 'SELECT 1' >/dev/null 2>&1; then
        vok "owned cluster accepts socket connections"
      else
        vbad "postmaster.pid exists but owned cluster does not accept socket connections (see $LOGD/postgres.log)"
      fi
    else
      vwarn "psql missing; cluster socket not probed"
    fi
  else
    vwarn "owned cluster is not running (no postmaster.pid); start it with pg_ctl -D \"$PGD\" -l \"$LOGD/postgres.log\" -w start before bootstrapping the api agent"
  fi
  if [ -e "$DH/web-bundle" ] || [ -L "$DH/web-bundle" ]; then
    if [ -d "$DH/web-bundle" ] && [ ! -L "$DH/web-bundle" ]; then
      vok "pre-placed web bundle is a non-symlink directory: $DH/web-bundle"
      if [ "$web_orphan" = 1 ]; then
        vwarn "pre-placed web bundle $DH/web-bundle is not referenced by config webBundleDir; the installer preserves config unchanged (serve it needs a new data home or a manual config edit)"
      fi
    else
      vbad "pre-placed web bundle is not a non-symlink directory: $DH/web-bundle; the installer would refuse it"
    fi
  fi
  if [ "$JOBS" = 1 ]; then
    if [ -f "$JMAN" ]; then
      vok "jobs manifest exists: $JMAN"
      jm="$(modep "$JMAN")"
      if [ "$jm" = "600" ]; then
        vok "jobs manifest mode 0600"
      else
        vbad "jobs manifest mode is ${jm:-unknown}, expected 0600"
      fi
      jm_ver=0
      if command -v python3 >/dev/null 2>&1; then
        if python3 -c 'import json,sys
def _hook(pairs):
    d={}
    for k,v in pairs:
        if k in d: raise ValueError(k)
        d[k]=v
    return d
d=json.load(open(sys.argv[1],encoding="utf-8"),object_pairs_hook=_hook); sys.exit(0 if type(d.get("version")) is int and d.get("version") == 1 else 1)' "$JMAN" 2>/dev/null; then
          jm_ver=1
        fi
      elif grep -Eq '"version"[[:space:]]*:[[:space:]]*1([^0-9.]|$)' "$JMAN"; then
        jm_ver=1
      fi
      if [ "$jm_ver" = 1 ]; then
        vok "jobs manifest version 1"
      else
        vbad "jobs manifest has no version 1: $JMAN"
      fi
    else
      vbad "jobs manifest missing: $JMAN (run the installer with --jobs-roles)"
    fi
    if [ -f "$SEC" ] && [ -f "$PGD/postmaster.pid" ] && psql -h "$SOCK" -p "$DBPORT" -U postgres -d postgres -tAc 'SELECT 1' >/dev/null 2>&1; then
      cjp="$(sed -n 's/^ERPX_LOCAL_CONTROL_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
      if hexpw "$cjp" && vlogin "$CTL_JOBS_ROLE" "$cjp"; then
        vok "control jobs role logs in over TCP: $CTL_JOBS_ROLE"
      else
        vbad "control jobs role cannot log in over TCP: $CTL_JOBS_ROLE"
      fi
      hjp="$(sed -n 's/^ERPX_LOCAL_HOLDING_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
      if hexpw "$hjp" && vlogin "$HLD_JOBS_ROLE" "$hjp"; then
        vok "holding jobs role logs in over TCP: $HLD_JOBS_ROLE"
      else
        vbad "holding jobs role cannot log in over TCP: $HLD_JOBS_ROLE"
      fi
      if [ "$cfg_rc" = 1 ]; then
        crjp="$(sed -n 's/^ERPX_LOCAL_CONTROL_READ_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
        if hexpw "$crjp" && vlogin "$CTL_READ_JOBS_ROLE" "$crjp"; then
          vok "control-read jobs role logs in over TCP: $CTL_READ_JOBS_ROLE"
        else
          vbad "control-read jobs role cannot log in over TCP: $CTL_READ_JOBS_ROLE"
        fi
      fi
      if [ "$cfg_rh" = 1 ]; then
        hrjp="$(sed -n 's/^ERPX_LOCAL_HOLDING_READ_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
        if hexpw "$hrjp" && vlogin "$HLD_READ_JOBS_ROLE" "$hrjp"; then
          vok "holding-read jobs role logs in over TCP: $HLD_READ_JOBS_ROLE"
        else
          vbad "holding-read jobs role cannot log in over TCP: $HLD_READ_JOBS_ROLE"
        fi
      fi
    else
      vwarn "jobs role logins not probed (secrets file, running cluster or socket unavailable)"
    fi
  elif [ -f "$JMAN" ]; then
    vwarn "jobs manifest present but no --jobs-roles was given to compare: $JMAN"
  fi
  if [ "$vf" = 0 ]; then
    printf 'VERIFY: all checks passed for %s\n' "$DH"
    exit 0
  fi
  printf 'VERIFY: %s check(s) failed for %s\n' "$vf" "$DH"
  exit 1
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
if [ -n "$WEB" ] && { [ ! -d "$WEB" ] || [ -L "$WEB" ]; }; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned web bundle check would fail, not an existing directory: %s\n' "$WEB"
  else
    die "web bundle dir is not an existing directory: $WEB (pass --web-bundle-dir PATH to an existing non-symlink directory)"
  fi
fi
if [ "$dbport_collision" = 1 ]; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned port check would fail, effective database port %s collides with a requested listen port (%s); database and api must bind different ports\n' "$DBPORT" "$LISTEN"
  else
    die "effective database port $DBPORT collides with a requested listen port ($LISTEN); database and api must bind different ports (choose a different --database-port or --listen, or a new --data-home)"
  fi
fi
if [ "$have_mark" = 0 ] && [ "$DRY" = 0 ] && busy; then
  die "127.0.0.1:$DBPORT already accepts connections and $MARK is absent: a cluster that is not ERPX Local owns the port; refusing to share it (stop that cluster or pick another --data-home)"
fi
if [ "$have_cfg" = 1 ] && [ "$cfg_has_dbport" = 1 ] && [ -z "$cfg_dbport_field" ]; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned config check would fail, databasePort in %s is missing or not a number; refusing to reuse a malformed config\n' "$CFG"
  else
    die "existing $CFG databasePort is missing or not a number; refusing to reuse it (fix or remove $CFG manually)"
  fi
fi
if [ "$have_pgd" = 1 ] && [ "$have_mark" = 0 ]; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned data home check would fail, cluster data at %s without ERPX Local marker %s; refusing to adopt an unrelated existing cluster\n' "$PGD" "$MARK"
  else
    die "cluster data exists at $PGD but ERPX Local marker $MARK is absent: PG_VERSION alone is not ownership; refusing to adopt or mutate an unrelated existing cluster (choose a new --data-home, or restore the marker manually only if you have confirmed this is your ERPX Local cluster)"
  fi
fi
if [ -n "$LAN" ] && [ "$have_crt" = 1 ] && ! certok; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned cert validation would fail, existing pair does not match: %s and %s\n' "$CRT" "$KEY"
  else
    die "existing LAN cert/key pair does not validate (corrupt or mismatched): $CRT and $KEY; remove or repair both files and re-run (they are never silently overwritten)"
  fi
fi
if [ "$dh_link" = 1 ] || [ -L "$DH" ]; then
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
if [ "$dh_busy" = 1 ] && [ "$have_mark" = 0 ] && [ "$have_cfg" = 0 ] && [ "$have_sec" = 0 ] && [ "$have_pgd" = 0 ] && [ "$have_crt" = 0 ]; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned data home check would fail, contains entries that are not ERPX Local files: %s\n' "$DH"
  else
    die "data home contains entries that are not ERPX Local files; refusing to adopt it (choose an empty or new --data-home, or remove the unrelated entries manually): $DH"
  fi
fi
if [ "$web_bad" = 1 ]; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned data home check would fail, pre-placed web bundle is not a non-symlink directory: %s\n' "$DH/web-bundle"
  else
    die "pre-placed web bundle $DH/web-bundle is not a non-symlink directory; refusing (remove it or replace it with a real directory, or pass --web-bundle-dir PATH)"
  fi
fi
if { [ -e "$PST" ] || [ -L "$PST" ]; } && ! pown; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned plist check would fail, existing plist %s does not belong to this install (label %s, binary %s, data home %s); a real install would refuse to replace it or bootout gui/%s/%s\n' "$PST" "$LABEL" "$BIN" "$DH" "$U_ID" "$LABEL"
  else
    die "existing plist $PST does not belong to this install (label $LABEL, binary $BIN, data home $DH); refusing to replace it or bootout gui/$U_ID/$LABEL (pick a different --label/--plist-dir/--data-home/--binary, or remove or fix the foreign plist manually)"
  fi
fi
if [ "$LOAD" = 1 ] && agent_loaded && ! lown; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned launch check would fail, loaded agent gui/%s/%s does not match this install (plist %s, binary %s, data home %s); a real install would refuse to bootout it\n' "$U_ID" "$LABEL" "$PST" "$BIN" "$DH"
  else
    die "loaded agent gui/$U_ID/$LABEL does not match this install (plist $PST, binary $BIN, data home $DH); refusing to bootout it (pick a different --label/--plist-dir/--data-home/--binary, or bootout and remove the foreign agent manually after confirming ownership)"
  fi
fi

if [ "$DRY" = 1 ]; then
  printf 'DRY-RUN: plan for data home %s (nothing will be executed)\n' "$DH"
  if [ "$have_mark" = 0 ]; then
    if busy; then
      printf 'DRY-RUN: WARN planned port check would fail, 127.0.0.1:%s already accepts connections and no ERPX Local marker at %s yet; a real install would refuse to share the port\n' "$DBPORT" "$MARK"
    else
      printf 'DRY-RUN: verified 127.0.0.1:%s is free (no ERPX Local marker at %s yet)\n' "$DBPORT" "$MARK"
    fi
  else
    printf 'DRY-RUN: SKIPPED port ownership check; ERPX Local marker present at %s\n' "$MARK"
  fi
  printf 'DRY-RUN: would create %s (mode 0700), %s and %s\n' "$DH" "$LOGD" "$SOCK"
  if [ "$web_adopted" = 1 ]; then
    printf 'DRY-RUN: would adopt pre-placed web bundle %s as webBundleDir (no --web-bundle-dir given)\n' "$WEB"
  fi
  if [ "$have_sec" = 1 ]; then
    printf 'DRY-RUN: SKIPPED password generation; %s exists\n' "$SEC"
    if [ "$RC" = 1 ] && ! grep -q '^ERPX_LOCAL_CONTROL_READ_PASSWORD=' "$SEC"; then
      printf 'DRY-RUN: would add a missing control-read password to %s (recovered from %s when present)\n' "$SEC" "$CFG"
    fi
    if [ "$RH" = 1 ] && ! grep -q '^ERPX_LOCAL_HOLDING_READ_PASSWORD=' "$SEC"; then
      printf 'DRY-RUN: would add a missing holding-read password to %s (recovered from %s when present)\n' "$SEC" "$CFG"
    fi
    if [ "$JOBS" = 1 ]; then
      if ! grep -q '^ERPX_LOCAL_CONTROL_JOBS_PASSWORD=' "$SEC"; then
        printf 'DRY-RUN: would add a missing control-jobs password to %s\n' "$SEC"
      fi
      if ! grep -q '^ERPX_LOCAL_HOLDING_JOBS_PASSWORD=' "$SEC"; then
        printf 'DRY-RUN: would add a missing holding-jobs password to %s\n' "$SEC"
      fi
      if [ "$RC" = 1 ] && ! grep -q '^ERPX_LOCAL_CONTROL_READ_JOBS_PASSWORD=' "$SEC"; then
        printf 'DRY-RUN: would add a missing control-read-jobs password to %s\n' "$SEC"
      fi
      if [ "$RH" = 1 ] && ! grep -q '^ERPX_LOCAL_HOLDING_READ_JOBS_PASSWORD=' "$SEC"; then
        printf 'DRY-RUN: would add a missing holding-read-jobs password to %s\n' "$SEC"
      fi
    fi
  elif [ "$have_cfg" = 1 ]; then
    printf 'DRY-RUN: SKIPPED password generation; would reuse values from %s into %s\n' "$CFG" "$SEC"
  else
    if [ "$RC" = 1 ] || [ "$RH" = 1 ]; then
      printf 'DRY-RUN: would generate passwords (openssl rand -hex 32) into %s (mode 0600, never printed)\n' "$SEC"
    else
      printf 'DRY-RUN: would generate two passwords (openssl rand -hex 32) into %s (mode 0600, never printed)\n' "$SEC"
    fi
  fi
  if [ "$JOBS" = 1 ] && [ "$have_sec" = 0 ]; then
    printf 'DRY-RUN: would include jobs passwords in %s (mode 0600, never printed)\n' "$SEC"
  fi
  if [ "$have_pgd" = 1 ]; then
    printf 'DRY-RUN: SKIPPED initdb; cluster data exists at %s\n' "$PGD"
  else
    printf 'DRY-RUN: would run: initdb -D "%s" -U postgres --auth-local=trust --auth-host=scram-sha-256\n' "$PGD"
    printf 'DRY-RUN: would set port=%s, listen_addresses=127.0.0.1, unix_socket_directories=%s in %s\n' "$DBPORT" "$SOCK" "$PGD/postgresql.conf"
  fi
  printf 'DRY-RUN: would write cluster marker %s if absent\n' "$MARK"
  printf 'DRY-RUN: would start owned cluster if not running: pg_ctl -D "%s" -l "%s" -w start (socket dir %s)\n' "$PGD" "$LOGD/postgres.log" "$SOCK"
  printf 'DRY-RUN: would create role %s LOGIN NOCREATEDB NOCREATEROLE if absent (password from %s)\n' "$CTL_ROLE" "$SEC"
  printf 'DRY-RUN: would create role %s LOGIN NOCREATEDB NOCREATEROLE if absent (password from %s)\n' "$HLD_ROLE" "$SEC"
  if [ "$RC" = 1 ]; then
    printf 'DRY-RUN: would create role %s LOGIN NOCREATEDB NOCREATEROLE if absent (password from %s)\n' "$CTL_READ_ROLE" "$SEC"
  fi
  if [ "$RH" = 1 ]; then
    printf 'DRY-RUN: would create role %s LOGIN NOCREATEDB NOCREATEROLE if absent (password from %s)\n' "$HLD_READ_ROLE" "$SEC"
  fi
  if [ "$JOBS" = 1 ]; then
    printf 'DRY-RUN: would create role %s LOGIN NOCREATEDB NOCREATEROLE if absent (password from %s)\n' "$CTL_JOBS_ROLE" "$SEC"
    printf 'DRY-RUN: would create role %s LOGIN NOCREATEDB NOCREATEROLE if absent (password from %s)\n' "$HLD_JOBS_ROLE" "$SEC"
    if [ "$RC" = 1 ]; then
      printf 'DRY-RUN: would create role %s LOGIN NOCREATEDB NOCREATEROLE if absent (password from %s)\n' "$CTL_READ_JOBS_ROLE" "$SEC"
    fi
    if [ "$RH" = 1 ]; then
      printf 'DRY-RUN: would create role %s LOGIN NOCREATEDB NOCREATEROLE if absent (password from %s)\n' "$HLD_READ_JOBS_ROLE" "$SEC"
    fi
  fi
  printf 'DRY-RUN: would create database %s OWNER %s if absent\n' "$CTL_DB" "$CTL_ROLE"
  printf 'DRY-RUN: would create database %s OWNER %s if absent\n' "$HLD_DB" "$HLD_ROLE"
  if [ "$RC" = 1 ]; then
    printf 'DRY-RUN: would create database %s OWNER %s if absent\n' "$CTL_READ_DB" "$CTL_READ_ROLE"
  fi
  if [ "$RH" = 1 ]; then
    printf 'DRY-RUN: would create database %s OWNER %s if absent\n' "$HLD_READ_DB" "$HLD_READ_ROLE"
  fi
  if [ "$RC" = 1 ] || [ "$RH" = 1 ]; then
    printf 'DRY-RUN: would verify all roles log in over TCP with passwords from %s and all databases are owned by their roles\n' "$SEC"
  else
    printf 'DRY-RUN: would verify both roles log in over TCP with passwords from %s and both databases are owned by their roles\n' "$SEC"
  fi
  if [ "$JOBS" = 1 ]; then
    printf 'DRY-RUN: would verify jobs roles log in over TCP with passwords from %s\n' "$SEC"
    if [ "$have_jman" = 1 ]; then
      printf 'DRY-RUN: SKIPPED jobs manifest write; %s exists and is never overwritten\n' "$JMAN"
    else
      printf 'DRY-RUN: would write jobs manifest %s (mode 0600, version 1, slot h001; never overwrites an existing manifest)\n' "$JMAN"
    fi
    printf 'DRY-RUN: would grant jobs roles CONNECT (in postgres), USAGE ON SCHEMA public, SELECT/INSERT/UPDATE/DELETE ON ALL TABLES, USAGE/SELECT ON ALL SEQUENCES and SELECT ON erpx_migrations in each database once erpx_migrations exists (DEFERRED like the seed until first server start, re-granted on re-run)\n'
  fi
  if [ -n "$LAN" ]; then
    if [ "$have_crt" = 1 ]; then
      printf 'DRY-RUN: SKIPPED LAN certificate generation; %s and %s exist (would validate the pair pubkey match before reuse)\n' "$CRT" "$KEY"
    else
      cdays=825
      if [ -n "$LAN_DAYS" ]; then
        cdays="$LAN_DAYS"
      fi
      printf 'DRY-RUN: would generate self-signed LAN cert/key: openssl req -x509 -newkey rsa:2048 -nodes -keyout "%s" -out "%s" -days %s (SAN IP:%s,DNS:local.erpx.local,DNS:account.erpx.local); key chmod 0600; would print SHA-256 DER fingerprint\n' "$KEY" "$CRT" "$cdays" "$LAN_IP"
    fi
  fi
  if [ "$have_cfg" = 1 ]; then
    printf 'DRY-RUN: SKIPPED config write; %s exists and is never overwritten\n' "$CFG"
    if [ "$cfg_mismatch" = 1 ]; then
      printf 'DRY-RUN: WARN existing config listen (%s) differs from requested (%s); preserved unchanged\n' "${cfg_listen:-missing}" "$LISTEN"
    fi
    if [ "$lan_mismatch" = 1 ]; then
      printf 'DRY-RUN: WARN existing config LAN settings (lanListen %s) differ from requested (%s); preserved unchanged\n' "${cfg_lan:-missing}" "$LAN"
    fi
    if [ "$dbport_mismatch" = 1 ]; then
      printf 'DRY-RUN: WARN existing config database port (%s) differs from requested (%s); preserved unchanged\n' "$cfg_dbport_eff" "${DBPORT_RAW:-$DBPORT}"
    fi
    if [ "$reads_mismatch" = 1 ]; then
      printf 'DRY-RUN: WARN existing config read databases (controlRead present=%s holdingRead present=%s) differ from requested --read-databases; preserved unchanged\n' "$cfg_rc" "$cfg_rh"
    fi
    if [ "$web_mismatch" = 1 ]; then
      printf 'DRY-RUN: WARN existing config webBundleDir (%s) differs from requested (%s); preserved unchanged\n' "${cfg_web:-missing}" "$WEB"
    fi
    if [ "$web_orphan" = 1 ]; then
      printf 'DRY-RUN: WARN pre-placed web bundle %s is not referenced by config webBundleDir; preserved unchanged (serve it needs a new data home or a manual config edit)\n' "$DH/web-bundle"
    fi
    if [ "$have_cli" = 1 ]; then
      printf 'DRY-RUN: SKIPPED client config write; %s exists and is never overwritten\n' "$CLI"
      dry_cli_base="$(sed -n 's/.*"baseUrl": *"\([^"]*\)".*/\1/p' "$CLI" 2>/dev/null | head -n 1)"
      if [ -n "$cfg_listen" ] && [ "$dry_cli_base" != "http://$cfg_listen" ]; then
        printf 'DRY-RUN: WARN existing client config baseUrl differs from config listen (http://%s); preserved unchanged\n' "$cfg_listen"
      fi
    elif [ -n "$cfg_listen" ]; then
      printf 'DRY-RUN: would write client config %s (mode 0600): baseUrl http://%s, holdingSlug local\n' "$CLI" "$cfg_listen"
    else
      printf 'DRY-RUN: WARN existing config listen could not be read; client config would not be written\n'
    fi
  else
    printf 'DRY-RUN: would write %s (mode 0600): listen %s, database postgres://%s:<password>@127.0.0.1:%s/%s, holdingDatabase postgres://%s:<password>@127.0.0.1:%s/%s\n' "$CFG" "$LISTEN" "$CTL_ROLE" "$DBPORT" "$CTL_DB" "$HLD_ROLE" "$DBPORT" "$HLD_DB"
    if [ "$emit_dbport" = 1 ]; then
      printf 'DRY-RUN: config databasePort=%s (all database URLs use this port)\n' "$DBPORT"
    fi
    if [ "$RC" = 1 ]; then
      printf 'DRY-RUN: config controlReadDatabase postgres://%s:<password>@127.0.0.1:%s/%s\n' "$CTL_READ_ROLE" "$DBPORT" "$CTL_READ_DB"
    fi
    if [ "$RH" = 1 ]; then
      printf 'DRY-RUN: config holdingReadDatabase postgres://%s:<password>@127.0.0.1:%s/%s\n' "$HLD_READ_ROLE" "$DBPORT" "$HLD_READ_DB"
    fi
    if [ -n "$LAN" ]; then
      if [ -n "$EXPIRY" ]; then
        printf 'DRY-RUN: config LAN fields: lanSharing=true, lanListen=%s, lanTlsCert=%s, lanTlsKey=%s, lanExpiresAt=%s\n' "$LAN" "$CRT" "$KEY" "$EXPIRY"
      else
        printf 'DRY-RUN: config LAN fields: lanSharing=true, lanListen=%s, lanTlsCert=%s, lanTlsKey=%s (no expiry)\n' "$LAN" "$CRT" "$KEY"
      fi
    fi
    if [ -n "$WEB" ]; then
      printf 'DRY-RUN: config webBundleDir=%s\n' "$WEB"
    fi
    if [ "$have_cli" = 1 ]; then
      printf 'DRY-RUN: SKIPPED client config write; %s exists and is never overwritten\n' "$CLI"
    else
      printf 'DRY-RUN: would write client config %s (mode 0600): baseUrl http://%s, holdingSlug local\n' "$CLI" "$LISTEN"
    fi
  fi
  if [ -n "$EXTRA_ENV" ]; then
    printf 'DRY-RUN: plist environment will also set: %s\n' "$(printf '%s' "$EXTRA_ENV" | tr '\n' ' ')"
  fi
  printf 'DRY-RUN: would seed holding_bindings (h001/local) in %s via socket superuser once the table exists; otherwise DEFERRED until after first server start (server applies Control migrations at startup)\n' "$CTL_DB"
  printf 'DRY-RUN: would verify executable server binary %s\n' "$BIN"
  printf 'DRY-RUN: would write rendered plist to %s (label %s, linted first when a validator is available, published by tmp+rename)\n' "$PST" "$LABEL"
  pout="$(render)"
  warnlint=0
  lrc=0
  printf '%s\n' "$pout" | lintr || lrc=$?
  if [ "$lrc" = 1 ]; then
    die "rendered plist does not parse (dry-run template check failed): $PST"
  fi
  if [ "$lrc" = 2 ]; then
    warnlint=1
  fi
  if [ "$warnlint" = 1 ]; then
    printf 'DRY-RUN: WARN no plist validator (python3) on PATH; rendered plist not linted\n'
  fi
  printf 'PLIST_BEGIN\n%s\nPLIST_END\n' "$pout"
  if [ "$LOAD" = 1 ]; then
    if { [ -e "$PST" ] || [ -L "$PST" ]; } && ! pown; then
      printf 'DRY-RUN: would REFUSE to replace plist %s or bootout gui/%s/%s (existing plist does not belong to this install: label %s, binary %s, data home %s)\n' "$PST" "$U_ID" "$LABEL" "$LABEL" "$BIN" "$DH"
    elif agent_loaded && ! lown; then
      printf 'DRY-RUN: would REFUSE to bootout gui/%s/%s (loaded agent does not match this install: plist %s, binary %s, data home %s)\n' "$U_ID" "$LABEL" "$PST" "$BIN" "$DH"
    else
      printf 'DRY-RUN: would run: launchctl bootout gui/%s/%s (only if the agent is already loaded and its plist path, binary and --local-config data home match this install exactly, so a relaunch reloads the freshly written plist; skipped on a clean install where it is absent)\n' "$U_ID" "$LABEL"
      printf 'DRY-RUN: would run: launchctl bootstrap gui/%s "%s"\n' "$U_ID" "$PST"
      printf 'DRY-RUN: would wait up to 30s for holding_bindings, then seed and grant jobs; if the table never appears it warns with the log paths instead of reporting a silent success\n'
    fi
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
if [ "$web_adopted" = 1 ]; then
  printf 'ADOPTED: pre-placed web bundle %s as webBundleDir (no --web-bundle-dir given)\n' "$WEB"
fi

cpw=""
hpw=""
crpw=""
hrpw=""
cjpw=""
hjpw=""
crjpw=""
hrjpw=""
if [ "$have_sec" = 1 ]; then
  printf 'SKIPPED: %s exists; reusing passwords\n' "$SEC"
  cpw="$(sed -n 's/^ERPX_LOCAL_CONTROL_PASSWORD=//p' "$SEC" | head -n 1)"
  hpw="$(sed -n 's/^ERPX_LOCAL_HOLDING_PASSWORD=//p' "$SEC" | head -n 1)"
  hexpw "$cpw" || die "secrets file has a missing or malformed control password (expected 64 hex chars); refusing: $SEC"
  hexpw "$hpw" || die "secrets file has a missing or malformed holding password (expected 64 hex chars); refusing: $SEC"
  if [ "$RC" = 1 ]; then
    crpw="$(sed -n 's/^ERPX_LOCAL_CONTROL_READ_PASSWORD=//p' "$SEC" | head -n 1)"
    if hexpw "$crpw"; then
      :
    elif grep -q '^ERPX_LOCAL_CONTROL_READ_PASSWORD=' "$SEC"; then
      die "secrets file has a malformed control-read password (expected 64 hex chars); refusing: $SEC"
    else
      crpw="$(sed -n 's|.*erpx_local_control_read_app:\([^@]*\)@127\.0\.0\.1:[0-9]*/erpx_local_control_read".*|\1|p' "$CFG" 2>/dev/null | head -n 1 || true)"
      if ! hexpw "$crpw"; then
        crpw="$(openssl rand -hex 32)"
      fi
      printf 'ERPX_LOCAL_CONTROL_READ_PASSWORD=%s\n' "$crpw" >> "$SEC"
      printf 'WROTE: control-read password appended to %s (0600, value never printed)\n' "$SEC"
    fi
  fi
  if [ "$RH" = 1 ]; then
    hrpw="$(sed -n 's/^ERPX_LOCAL_HOLDING_READ_PASSWORD=//p' "$SEC" | head -n 1)"
    if hexpw "$hrpw"; then
      :
    elif grep -q '^ERPX_LOCAL_HOLDING_READ_PASSWORD=' "$SEC"; then
      die "secrets file has a malformed holding-read password (expected 64 hex chars); refusing: $SEC"
    else
      hrpw="$(sed -n 's|.*erpx_local_holding_read_app:\([^@]*\)@127\.0\.0\.1:[0-9]*/erpx_local_holding_read".*|\1|p' "$CFG" 2>/dev/null | head -n 1 || true)"
      if ! hexpw "$hrpw"; then
        hrpw="$(openssl rand -hex 32)"
      fi
      printf 'ERPX_LOCAL_HOLDING_READ_PASSWORD=%s\n' "$hrpw" >> "$SEC"
      printf 'WROTE: holding-read password appended to %s (0600, value never printed)\n' "$SEC"
    fi
  fi
  if [ "$JOBS" = 1 ]; then
    cjpw="$(sed -n 's/^ERPX_LOCAL_CONTROL_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
    if hexpw "$cjpw"; then
      :
    elif grep -q '^ERPX_LOCAL_CONTROL_JOBS_PASSWORD=' "$SEC"; then
      die "secrets file has a malformed control-jobs password (expected 64 hex chars); refusing: $SEC"
    else
      cjpw="$(openssl rand -hex 32)"
      printf 'ERPX_LOCAL_CONTROL_JOBS_PASSWORD=%s\n' "$cjpw" >> "$SEC"
      printf 'WROTE: control-jobs password appended to %s (0600, value never printed)\n' "$SEC"
    fi
    hjpw="$(sed -n 's/^ERPX_LOCAL_HOLDING_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
    if hexpw "$hjpw"; then
      :
    elif grep -q '^ERPX_LOCAL_HOLDING_JOBS_PASSWORD=' "$SEC"; then
      die "secrets file has a malformed holding-jobs password (expected 64 hex chars); refusing: $SEC"
    else
      hjpw="$(openssl rand -hex 32)"
      printf 'ERPX_LOCAL_HOLDING_JOBS_PASSWORD=%s\n' "$hjpw" >> "$SEC"
      printf 'WROTE: holding-jobs password appended to %s (0600, value never printed)\n' "$SEC"
    fi
    if [ "$RC" = 1 ]; then
      crjpw="$(sed -n 's/^ERPX_LOCAL_CONTROL_READ_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
      if hexpw "$crjpw"; then
        :
      elif grep -q '^ERPX_LOCAL_CONTROL_READ_JOBS_PASSWORD=' "$SEC"; then
        die "secrets file has a malformed control-read-jobs password (expected 64 hex chars); refusing: $SEC"
      else
        crjpw="$(openssl rand -hex 32)"
        printf 'ERPX_LOCAL_CONTROL_READ_JOBS_PASSWORD=%s\n' "$crjpw" >> "$SEC"
        printf 'WROTE: control-read-jobs password appended to %s (0600, value never printed)\n' "$SEC"
      fi
    fi
    if [ "$RH" = 1 ]; then
      hrjpw="$(sed -n 's/^ERPX_LOCAL_HOLDING_READ_JOBS_PASSWORD=//p' "$SEC" | head -n 1)"
      if hexpw "$hrjpw"; then
        :
      elif grep -q '^ERPX_LOCAL_HOLDING_READ_JOBS_PASSWORD=' "$SEC"; then
        die "secrets file has a malformed holding-read-jobs password (expected 64 hex chars); refusing: $SEC"
      else
        hrjpw="$(openssl rand -hex 32)"
        printf 'ERPX_LOCAL_HOLDING_READ_JOBS_PASSWORD=%s\n' "$hrjpw" >> "$SEC"
        printf 'WROTE: holding-read-jobs password appended to %s (0600, value never printed)\n' "$SEC"
      fi
    fi
  fi
else
  if [ "$have_cfg" = 1 ]; then
    cpw="$(sed -n 's|.*erpx_local_control_app:\([^@]*\)@127\.0\.0\.1:[0-9]*/erpx_local_control".*|\1|p' "$CFG" | head -n 1)"
    hpw="$(sed -n 's|.*erpx_local_holding_app:\([^@]*\)@127\.0\.0\.1:[0-9]*/erpx_local_holding".*|\1|p' "$CFG" | head -n 1)"
    hexpw "$cpw" || die "secrets file missing and control password not recoverable as 64 hex chars from $CFG; refusing to overwrite it"
    hexpw "$hpw" || die "secrets file missing and holding password not recoverable as 64 hex chars from $CFG; refusing to overwrite it"
    if [ "$RC" = 1 ]; then
      crpw="$(sed -n 's|.*erpx_local_control_read_app:\([^@]*\)@127\.0\.0\.1:[0-9]*/erpx_local_control_read".*|\1|p' "$CFG" | head -n 1)"
      if [ "$cfg_rc" = 1 ] && ! hexpw "$crpw"; then
        die "secrets file missing and control-read password not recoverable as 64 hex chars from $CFG; refusing to overwrite it"
      fi
      if ! hexpw "$crpw"; then
        crpw="$(openssl rand -hex 32)"
      fi
    fi
    if [ "$RH" = 1 ]; then
      hrpw="$(sed -n 's|.*erpx_local_holding_read_app:\([^@]*\)@127\.0\.0\.1:[0-9]*/erpx_local_holding_read".*|\1|p' "$CFG" | head -n 1)"
      if [ "$cfg_rh" = 1 ] && ! hexpw "$hrpw"; then
        die "secrets file missing and holding-read password not recoverable as 64 hex chars from $CFG; refusing to overwrite it"
      fi
      if ! hexpw "$hrpw"; then
        hrpw="$(openssl rand -hex 32)"
      fi
    fi
    if [ "$JOBS" = 1 ]; then
      cjpw="$(openssl rand -hex 32)"
      hjpw="$(openssl rand -hex 32)"
      if [ "$RC" = 1 ]; then
        crjpw="$(openssl rand -hex 32)"
      fi
      if [ "$RH" = 1 ]; then
        hrjpw="$(openssl rand -hex 32)"
      fi
    fi
    sec_msg="RECOVERED: passwords extracted from existing $CFG into $SEC (0600)"
  else
    cpw="$(openssl rand -hex 32)"
    hpw="$(openssl rand -hex 32)"
    if [ "$RC" = 1 ]; then
      crpw="$(openssl rand -hex 32)"
    fi
    if [ "$RH" = 1 ]; then
      hrpw="$(openssl rand -hex 32)"
    fi
    if [ "$JOBS" = 1 ]; then
      cjpw="$(openssl rand -hex 32)"
      hjpw="$(openssl rand -hex 32)"
      if [ "$RC" = 1 ]; then
        crjpw="$(openssl rand -hex 32)"
      fi
      if [ "$RH" = 1 ]; then
        hrjpw="$(openssl rand -hex 32)"
      fi
    fi
    sec_msg="WROTE: $SEC (0600, values never printed)"
  fi
  stmp="$SEC.tmp.$$"
  rm -f "$stmp"
  {
    printf 'ERPX_LOCAL_CONTROL_PASSWORD=%s\n' "$cpw"
    printf 'ERPX_LOCAL_HOLDING_PASSWORD=%s\n' "$hpw"
    if [ "$RC" = 1 ]; then
      printf 'ERPX_LOCAL_CONTROL_READ_PASSWORD=%s\n' "$crpw"
    fi
    if [ "$RH" = 1 ]; then
      printf 'ERPX_LOCAL_HOLDING_READ_PASSWORD=%s\n' "$hrpw"
    fi
    if [ "$JOBS" = 1 ]; then
      printf 'ERPX_LOCAL_CONTROL_JOBS_PASSWORD=%s\n' "$cjpw"
      printf 'ERPX_LOCAL_HOLDING_JOBS_PASSWORD=%s\n' "$hjpw"
      if [ "$RC" = 1 ]; then
        printf 'ERPX_LOCAL_CONTROL_READ_JOBS_PASSWORD=%s\n' "$crjpw"
      fi
      if [ "$RH" = 1 ]; then
        printf 'ERPX_LOCAL_HOLDING_READ_JOBS_PASSWORD=%s\n' "$hrjpw"
      fi
    fi
  } > "$stmp"
  chmod 600 "$stmp"
  if ! ln "$stmp" "$SEC"; then
    rm -f "$stmp"
    die "could not publish $SEC without overwriting (it may have appeared during install); re-run to reuse it"
  fi
  rm -f "$stmp"
  printf '%s\n' "$sec_msg"
fi

if [ "$have_pgd" = 1 ]; then
  printf 'SKIPPED: owned cluster data exists at %s\n' "$PGD"
else
  initdb -D "$PGD" -U postgres --auth-local=trust --auth-host=scram-sha-256
  sq="$(printf '%s' "$SOCK" | sed "s/'/''/g")"
  printf "port = %s\n" "$DBPORT" >> "$PGD/postgresql.conf"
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
  printf 'STARTED: owned cluster on 127.0.0.1:%s (socket %s)\n' "$DBPORT" "$SOCK"
fi
wait_ready

mkrole "$CTL_ROLE" "$cpw"
mkrole "$HLD_ROLE" "$hpw"
if [ "$RC" = 1 ]; then
  mkrole "$CTL_READ_ROLE" "$crpw"
fi
if [ "$RH" = 1 ]; then
  mkrole "$HLD_READ_ROLE" "$hrpw"
fi
if [ "$JOBS" = 1 ]; then
  mkrole "$CTL_JOBS_ROLE" "$cjpw"
  mkrole "$HLD_JOBS_ROLE" "$hjpw"
  if [ "$RC" = 1 ]; then
    mkrole "$CTL_READ_JOBS_ROLE" "$crjpw"
  fi
  if [ "$RH" = 1 ]; then
    mkrole "$HLD_READ_JOBS_ROLE" "$hrjpw"
  fi
fi
mkdb "$CTL_DB" "$CTL_ROLE"
mkdb "$HLD_DB" "$HLD_ROLE"
if [ "$RC" = 1 ]; then
  mkdb "$CTL_READ_DB" "$CTL_READ_ROLE"
fi
if [ "$RH" = 1 ]; then
  mkdb "$HLD_READ_DB" "$HLD_READ_ROLE"
fi
vlogin "$CTL_ROLE" "$cpw" || die "role $CTL_ROLE cannot log in over TCP (127.0.0.1:$DBPORT) with the password in $SEC; the database role password has drifted, update it from $SEC (ALTER ROLE) or restore the matching secrets file"
vlogin "$HLD_ROLE" "$hpw" || die "role $HLD_ROLE cannot log in over TCP (127.0.0.1:$DBPORT) with the password in $SEC; the database role password has drifted, update it from $SEC (ALTER ROLE) or restore the matching secrets file"
if [ "$RC" = 1 ]; then
  vlogin "$CTL_READ_ROLE" "$crpw" || die "role $CTL_READ_ROLE cannot log in over TCP (127.0.0.1:$DBPORT) with the password in $SEC; the database role password has drifted, update it from $SEC (ALTER ROLE) or restore the matching secrets file"
fi
if [ "$RH" = 1 ]; then
  vlogin "$HLD_READ_ROLE" "$hrpw" || die "role $HLD_READ_ROLE cannot log in over TCP (127.0.0.1:$DBPORT) with the password in $SEC; the database role password has drifted, update it from $SEC (ALTER ROLE) or restore the matching secrets file"
fi
if [ "$RC" = 1 ] || [ "$RH" = 1 ]; then
  printf 'VERIFIED: all roles log in over TCP; all databases owned by their roles\n'
else
  printf 'VERIFIED: both roles log in over TCP; both databases owned by their roles\n'
fi
if [ "$JOBS" = 1 ]; then
  vlogin "$CTL_JOBS_ROLE" "$cjpw" || die "role $CTL_JOBS_ROLE cannot log in over TCP (127.0.0.1:$DBPORT) with the password in $SEC; the database role password has drifted, update it from $SEC (ALTER ROLE) or restore the matching secrets file"
  vlogin "$HLD_JOBS_ROLE" "$hjpw" || die "role $HLD_JOBS_ROLE cannot log in over TCP (127.0.0.1:$DBPORT) with the password in $SEC; the database role password has drifted, update it from $SEC (ALTER ROLE) or restore the matching secrets file"
  if [ "$RC" = 1 ]; then
    vlogin "$CTL_READ_JOBS_ROLE" "$crjpw" || die "role $CTL_READ_JOBS_ROLE cannot log in over TCP (127.0.0.1:$DBPORT) with the password in $SEC; the database role password has drifted, update it from $SEC (ALTER ROLE) or restore the matching secrets file"
  fi
  if [ "$RH" = 1 ]; then
    vlogin "$HLD_READ_JOBS_ROLE" "$hrjpw" || die "role $HLD_READ_JOBS_ROLE cannot log in over TCP (127.0.0.1:$DBPORT) with the password in $SEC; the database role password has drifted, update it from $SEC (ALTER ROLE) or restore the matching secrets file"
  fi
  printf 'VERIFIED: jobs roles log in over TCP\n'
  grant_jobs_all
fi

if [ "$JOBS" = 1 ]; then
  if [ -f "$JMAN" ]; then
    printf 'SKIPPED: jobs manifest exists; never overwritten: %s\n' "$JMAN"
  else
    ctljurl="postgres://${CTL_JOBS_ROLE}:${cjpw}@127.0.0.1:${DBPORT}/${CTL_DB}"
    hldjurl="postgres://${HLD_JOBS_ROLE}:${hjpw}@127.0.0.1:${DBPORT}/${HLD_DB}"
    crjurl="$ctljurl"
    hrjurl="$hldjurl"
    if [ "$RC" = 1 ]; then
      crjurl="postgres://${CTL_READ_JOBS_ROLE}:${crjpw}@127.0.0.1:${DBPORT}/${CTL_READ_DB}"
    fi
    if [ "$RH" = 1 ]; then
      hrjurl="postgres://${HLD_READ_JOBS_ROLE}:${hrjpw}@127.0.0.1:${DBPORT}/${HLD_READ_DB}"
    fi
    jtmp="$JMAN.tmp.$$"
    rm -f "$jtmp"
    {
      printf '{\n'
      printf '  "version": 1,\n'
      printf '  "databases": {\n'
      printf '    "CONTROL_DB": "%s",\n' "$ctljurl"
      printf '    "CONTROL_READ_DB": "%s",\n' "$crjurl"
      printf '    "HOLDING_H001_DB": "%s",\n' "$hldjurl"
      printf '    "HOLDING_H001_READ_DB": "%s"\n' "$hrjurl"
      printf '  },\n'
      printf '  "slots": [{"id": "h001", "write": "HOLDING_H001_DB", "read": "HOLDING_H001_READ_DB", "files": "HOLDING_H001_FILES"}]\n'
      printf '}\n'
    } > "$jtmp"
    chmod 600 "$jtmp"
    if ! ln "$jtmp" "$JMAN"; then
      rm -f "$jtmp"
      die "jobs manifest appeared during install; refusing to overwrite it: $JMAN (re-run; existing manifest is always preserved)"
    fi
    rm -f "$jtmp"
    printf 'WROTE: %s (0600, version 1)\n' "$JMAN"
  fi
fi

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
      printf 'subjectAltName = IP:%s,DNS:local.erpx.local,DNS:account.erpx.local\n' "$LAN_IP"
    } > "$cnf"
    if ! openssl req -x509 -newkey rsa:2048 -nodes -keyout "$KEY" -out "$CRT" -days "$cdays" -config "$cnf"; then
      rm -f "$cnf"
      die "LAN certificate generation failed; partial files may exist at $CRT and $KEY (remove both and re-run)"
    fi
    rm -f "$cnf"
    chmod 600 "$KEY"
    printf 'GENERATED: LAN certificate %s (key 0600)\n' "$CRT"
  fi
  fp="$(openssl x509 -in "$CRT" -outform DER | openssl dgst -sha256 | sed 's/^.*= //')"
  printf 'LAN CERT SHA-256 FINGERPRINT: %s\n' "$fp"
fi

if [ "$have_cfg" = 1 ]; then
  printf 'SKIPPED: %s exists; never overwritten\n' "$CFG"
  if [ "$cfg_mismatch" = 1 ]; then
    warn "existing $CFG listen (${cfg_listen:-missing}) differs from requested $LISTEN; preserved unchanged (a new --listen needs a new data home or a manual config edit)"
  fi
  if [ "$lan_mismatch" = 1 ]; then
    warn "existing $CFG LAN settings (lanListen ${cfg_lan:-missing}) differ from requested $LAN; preserved unchanged (LAN changes need a new data home or a manual config edit)"
  fi
  if [ "$dbport_mismatch" = 1 ]; then
    warn "existing $CFG database port ($cfg_dbport_eff) differs from requested ${DBPORT_RAW:-$DBPORT}; preserved unchanged (a new --database-port needs a new data home or a manual config edit)"
  fi
  if [ "$reads_mismatch" = 1 ]; then
    warn "existing $CFG read databases (controlReadDatabase present=$cfg_rc holdingReadDatabase present=$cfg_rh) differ from requested --read-databases; preserved unchanged (read databases need a new data home or a manual config edit)"
  fi
  if [ "$web_mismatch" = 1 ]; then
    warn "existing $CFG webBundleDir (${cfg_web:-missing}) differs from requested $WEB; preserved unchanged (a new --web-bundle-dir needs a new data home or a manual config edit)"
  fi
  if [ "$web_orphan" = 1 ]; then
    warn "pre-placed web bundle $DH/web-bundle is not referenced by $CFG webBundleDir; preserved unchanged (serve it needs a new data home or a manual config edit)"
  fi
else
  ctmp="$CFG.tmp.$$"
  rm -f "$ctmp"
  {
    printf '{\n'
    printf '  "version": 1,\n'
    printf '  "mode": "local",\n'
    printf '  "transport": "direct-loopback",\n'
    printf '  "listen": "%s",\n' "$(je "$LISTEN")"
    printf '  "dataHome": "%s",\n' "$(je "$DH")"
    if [ -n "$WEB" ]; then
      printf '  "webBundleDir": "%s",\n' "$(je "$WEB")"
    fi
    printf '  "database": {"url": "postgres://%s:%s@127.0.0.1:%s/%s"},\n' "$CTL_ROLE" "$cpw" "$DBPORT" "$CTL_DB"
    hldcomma=","
    if [ "$RC" = 0 ] && [ "$RH" = 0 ] && [ "$emit_dbport" = 0 ] && [ -z "$LAN" ]; then
      hldcomma=""
    fi
    printf '  "holdingDatabase": {"url": "postgres://%s:%s@127.0.0.1:%s/%s"}%s\n' "$HLD_ROLE" "$hpw" "$DBPORT" "$HLD_DB" "$hldcomma"
    if [ "$RC" = 1 ]; then
      crccomma=","
      if [ "$RH" = 0 ] && [ "$emit_dbport" = 0 ] && [ -z "$LAN" ]; then
        crccomma=""
      fi
      printf '  "controlReadDatabase": {"url": "postgres://%s:%s@127.0.0.1:%s/%s"}%s\n' "$CTL_READ_ROLE" "$crpw" "$DBPORT" "$CTL_READ_DB" "$crccomma"
    fi
    if [ "$RH" = 1 ]; then
      hrccomma=","
      if [ "$emit_dbport" = 0 ] && [ -z "$LAN" ]; then
        hrccomma=""
      fi
      printf '  "holdingReadDatabase": {"url": "postgres://%s:%s@127.0.0.1:%s/%s"}%s\n' "$HLD_READ_ROLE" "$hrpw" "$DBPORT" "$HLD_READ_DB" "$hrccomma"
    fi
    if [ "$emit_dbport" = 1 ]; then
      dbpcomma=","
      if [ -z "$LAN" ]; then
        dbpcomma=""
      fi
      printf '  "databasePort": %s%s\n' "$DBPORT" "$dbpcomma"
    fi
    if [ -n "$LAN" ]; then
      printf '  "lanSharing": true,\n'
      printf '  "lanListen": "%s",\n' "$(je "$LAN")"
      printf '  "lanTlsCert": "%s",\n' "$(je "$CRT")"
      if [ -n "$EXPIRY" ]; then
        printf '  "lanTlsKey": "%s",\n' "$(je "$KEY")"
        printf '  "lanExpiresAt": %s\n' "$EXPIRY"
      else
        printf '  "lanTlsKey": "%s"\n' "$(je "$KEY")"
      fi
    fi
    printf '}\n'
  } > "$ctmp"
  chmod 600 "$ctmp"
  if ! ln "$ctmp" "$CFG"; then
    rm -f "$ctmp"
    die "config appeared during install; refusing to overwrite it: $CFG (re-run; existing config is always preserved)"
  fi
  rm -f "$ctmp"
  printf 'WROTE: %s (0600)\n' "$CFG"
fi

cli_listen="$LISTEN"
if [ "$have_cfg" = 1 ]; then
  cli_listen="$cfg_listen"
fi
if [ -f "$CLI" ]; then
  printf 'SKIPPED: client config exists; never overwritten: %s\n' "$CLI"
  if [ -n "$cli_listen" ] && ! grep -qF "\"baseUrl\": \"http://$(je "$cli_listen")\"" "$CLI" 2>/dev/null; then
    warn "existing $CLI baseUrl differs from config listen (http://$cli_listen); preserved unchanged (fix $CLI manually or remove it and re-run)"
  fi
elif [ -z "$cli_listen" ]; then
  warn "existing $CFG listen could not be read; client config not written (fix $CFG and re-run)"
else
  clitmp="$CLI.tmp.$$"
  rm -f "$clitmp"
  {
    printf '{\n'
    printf '  "version": 1,\n'
    printf '  "baseUrl": "http://%s",\n' "$(je "$cli_listen")"
    printf '  "holdingSlug": "local"\n'
    printf '}\n'
  } > "$clitmp"
  chmod 600 "$clitmp"
  if ! ln "$clitmp" "$CLI"; then
    rm -f "$clitmp"
    die "client config appeared during install; refusing to overwrite it: $CLI (re-run; existing client config is always preserved)"
  fi
  rm -f "$clitmp"
  printf 'WROTE: %s (0600)\n' "$CLI"
fi

seed
grant_jobs_all

mkdir -p "$PST_DIR"
ptmp="$(mktemp "$PST_DIR/.$LABEL.plist.XXXXXX")"
render > "$ptmp"
lrc=0
lintp "$ptmp" || lrc=$?
if [ "$lrc" = 1 ]; then
  rm -f "$ptmp"
  die "rendered api plist does not parse; refusing to install it: $PST"
fi
if [ "$lrc" = 2 ]; then
  warn "no plist validator (plutil/python3) on PATH; api plist written unvalidated"
fi
if { [ -e "$PST" ] || [ -L "$PST" ]; } && ! pown; then
  rm -f "$ptmp"
  die "existing plist $PST does not belong to this install (label $LABEL, binary $BIN, data home $DH); refusing to replace it"
fi
mv "$ptmp" "$PST"
printf 'WROTE: %s\n' "$PST"

if [ "$LOAD" = 1 ]; then
  if agent_loaded; then
    if ! lown; then
      die "loaded agent gui/$U_ID/$LABEL does not match this install (plist $PST, binary $BIN, data home $DH); refusing to bootout it"
    fi
    printf 'RELOADING: %s is already loaded in gui/%s; booting out so the freshly written plist takes effect\n' "$LABEL" "$U_ID"
    launchctl bootout "gui/$U_ID/$LABEL" || warn "launchctl bootout gui/$U_ID/$LABEL failed; the bootstrap below may fail while the old agent remains loaded"
  fi
  if launchctl bootstrap "gui/$U_ID" "$PST"; then
    printf 'LOADED: %s via launchctl bootstrap\n' "$LABEL"
    n=0
    while [ "$n" -lt 30 ]; do
      if has_table; then
        break
      fi
      n=$((n + 1))
      sleep 1
    done
    if ! has_table; then
      warn "holding_bindings did not appear within 30s of (re)load; the server may still be migrating or may have exited -- check $LOGD/local-api.error.log and $LOGD/local-api.log, then re-run the installer to seed and grant jobs"
    fi
    seed
    grant_jobs_all
  else
    warn "launchctl bootstrap failed (agent may already be loaded with an older plist)"
    warn "to (re)load run: launchctl bootout gui/$U_ID/$LABEL; launchctl bootstrap gui/$U_ID \"$PST\""
  fi
else
  if agent_loaded; then
    if lown; then
      printf 'NOT RELOADED: %s is already loaded, so the running agent still uses the previous plist. To apply the new plist run:\n' "$LABEL"
      printf '  launchctl bootout gui/%s/%s; launchctl bootstrap gui/%s "%s"\n' "$U_ID" "$LABEL" "$U_ID" "$PST"
    else
      warn "loaded agent gui/$U_ID/$LABEL does not match this install (plist $PST, binary $BIN, data home $DH); leaving it running (bootout refused: pick a different --label/--plist-dir/--data-home/--binary, or fix the foreign agent manually)"
    fi
  else
    printf 'NOT LOADED: install only. To start later run:\n'
    printf '  launchctl bootstrap gui/%s "%s"\n' "$U_ID" "$PST"
  fi
fi

printf 'DONE: ERPX Local installed under %s\n' "$DH"
printf '  config:  %s\n' "$CFG"
printf '  client config: %s\n' "$CLI"
printf '  listen:  %s\n' "$LISTEN"
sum_web="$WEB"
if [ "$have_cfg" = 1 ]; then
  sum_web="$cfg_web"
fi
if [ -n "$sum_web" ]; then
  printf '  web bundle: %s\n' "$sum_web"
fi
if [ "$emit_dbport" = 1 ]; then
  printf '  database port: %s\n' "$DBPORT"
fi
if [ "$RC" = 1 ] || [ "$RH" = 1 ]; then
  printf '  read databases: control=%s holding=%s\n' "$CTL_READ_DB" "$HLD_READ_DB"
fi
if [ "$JOBS" = 1 ]; then
  printf '  jobs manifest: %s (jobs LaunchAgent/loop management stays manual: erpx-server jobs --loop --database-manifest "%s")\n' "$JMAN" "$JMAN"
  jkeys=""
  if [ -n "$EXTRA_ENV" ]; then
    while IFS= read -r kv; do
      [ -n "$kv" ] || continue
      jkeys="$jkeys ${kv%%=*}"
    done <<EOF
$EXTRA_ENV
EOF
  fi
  printf '  jobs loop env parity: run the manual loop with the same scanner/preview environment as the plist EnvironmentVariables (keys:%s); without it the worker heartbeats attachments.ready=false and /api/health stays degraded (jobs.ready false) even with a fresh heartbeat\n' "$jkeys"
fi
if [ -n "$LAN" ]; then
  if [ -n "$EXPIRY" ]; then
    printf '  LAN:     %s (sharing expires at unix %s)\n' "$LAN" "$EXPIRY"
  else
    printf '  LAN:     %s (no expiry)\n' "$LAN"
  fi
fi
printf '  logs:    %s/local-api.log, %s/local-api.error.log, %s/postgres.log\n' "$LOGD" "$LOGD" "$LOGD"
printf 'Stop agent:    launchctl bootout gui/%s/%s\n' "$U_ID" "$LABEL"
printf 'Stop database: pg_ctl -D "%s" stop\n' "$PGD"
