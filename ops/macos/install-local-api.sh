#!/usr/bin/env bash
set -euo pipefail

DH="$HOME/Library/Application Support/ERPX Local"
LISTEN="127.0.0.1:3320"
LAN=""
LAN_DAYS=""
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
  until psql -h "$SOCK" -U postgres -d postgres -tAc 'SELECT 1' >/dev/null 2>&1; do
    n=$((n + 1))
    [ "$n" -le 30 ] || die "owned cluster did not accept socket connections after 30s; see $LOGD/postgres.log"
    sleep 1
  done
}
vlogin() {
  PGPASSWORD="$2" psql -h 127.0.0.1 -U "$1" -d postgres -tAc 'SELECT 1' >/dev/null 2>&1
}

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
  local found="" sql=""
  found="$(psql -h "$SOCK" -U postgres -d postgres -tAc "SELECT 1 FROM pg_roles WHERE rolname='$(sqesc "$1")'")"
  if [ "$found" = "1" ]; then
    printf 'SKIPPED: role %s exists\n' "$1"
    return 0
  fi
  sql="CREATE ROLE \"$1\" LOGIN NOCREATEDB NOCREATEROLE PASSWORD '$(sqesc "$2")';"
  printf '%s\n' "$sql" | psql -h "$SOCK" -U postgres -d postgres -v ON_ERROR_STOP=1
  printf 'CREATED: role %s (NOCREATEDB NOCREATEROLE)\n' "$1"
}

mkdb() {
  local found="" own=""
  found="$(psql -h "$SOCK" -U postgres -d postgres -tAc "SELECT 1 FROM pg_database WHERE datname='$(sqesc "$1")'")"
  if [ "$found" = "1" ]; then
    printf 'SKIPPED: database %s exists\n' "$1"
  else
    createdb -h "$SOCK" -U postgres -O "$2" "$1"
    printf 'CREATED: database %s OWNER %s\n' "$1" "$2"
  fi
  own="$(psql -h "$SOCK" -U postgres -d postgres -tAc "SELECT r.rolname FROM pg_database d JOIN pg_roles r ON r.oid=d.datdba WHERE d.datname='$(sqesc "$1")'")"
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

PGD="$DH/pgdata"
SOCK="$DH/pg-socket"
LOGD="$DH/logs"
CFG="$DH/private.json"
SEC="$DH/secrets.env"
MARK="$DH/.erpx-local-cluster"
CRT="$DH/lan.crt"
KEY="$DH/lan.key"
PST_DIR="$HOME/Library/LaunchAgents"
PST="$PST_DIR/com.erpx.local-api.plist"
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

dh_busy=0
if [ -d "$DH" ]; then
  for e in $(ls -A "$DH" 2>/dev/null || true); do
    case "$e" in
      logs|pg-socket|pgdata|secrets.env|private.json|.erpx-local-cluster|lan.crt|lan.key) ;;
      *) dh_busy=1 ;;
    esac
  done
fi

cfg_listen=""
cfg_lan=""
cfg_mismatch=0
lan_mismatch=0
if [ "$have_cfg" = 1 ]; then
  cfg_listen="$(sed -n 's/.*"listen": *"\([^"]*\)".*/\1/p' "$CFG" 2>/dev/null | head -n 1)"
  cfg_lan="$(sed -n 's/.*"lanListen": *"\([^"]*\)".*/\1/p' "$CFG" 2>/dev/null | head -n 1)"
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
    if grep -qF "@127.0.0.1:5432/${CTL_DB}" "$CFG" && grep -qF "@127.0.0.1:5432/${HLD_DB}" "$CFG"; then
      vok "config database URLs target the owned loopback databases (passwords not printed)"
    else
      vbad "config database URLs do not match the expected erpx_local_* loopback shape"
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
  chkplist "api" "$PST" "<string>$(xe "$CFG")</string>"
  if [ -f "$PGD/postmaster.pid" ]; then
    if command -v psql >/dev/null 2>&1; then
      if psql -h "$SOCK" -U postgres -d postgres -tAc 'SELECT 1' >/dev/null 2>&1; then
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
if [ "$have_mark" = 0 ] && [ "$DRY" = 0 ] && busy; then
  die "127.0.0.1:5432 already accepts connections and $MARK is absent: a cluster that is not ERPX Local owns the port; refusing to share it (stop that cluster or pick another --data-home)"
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
    printf 'DRY-RUN: SKIPPED initdb; cluster data exists at %s\n' "$PGD"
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
  printf 'DRY-RUN: would verify both roles log in over TCP with passwords from %s and both databases are owned by their roles\n' "$SEC"
  if [ -n "$LAN" ]; then
    if [ "$have_crt" = 1 ]; then
      printf 'DRY-RUN: SKIPPED LAN certificate generation; %s and %s exist (would validate the pair pubkey match before reuse)\n' "$CRT" "$KEY"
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
    if [ "$cfg_mismatch" = 1 ]; then
      printf 'DRY-RUN: WARN existing config listen (%s) differs from requested (%s); preserved unchanged\n' "${cfg_listen:-missing}" "$LISTEN"
    fi
    if [ "$lan_mismatch" = 1 ]; then
      printf 'DRY-RUN: WARN existing config LAN settings (lanListen %s) differ from requested (%s); preserved unchanged\n' "${cfg_lan:-missing}" "$LAN"
    fi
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
  printf 'DRY-RUN: would write rendered plist to %s (linted first when a validator is available, published by tmp+rename)\n' "$PST"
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
  hexpw "$cpw" || die "secrets file has a missing or malformed control password (expected 64 hex chars); refusing: $SEC"
  hexpw "$hpw" || die "secrets file has a missing or malformed holding password (expected 64 hex chars); refusing: $SEC"
else
  if [ "$have_cfg" = 1 ]; then
    cpw="$(sed -n 's|.*erpx_local_control_app:\([^@]*\)@127\.0\.0\.1:5432/erpx_local_control.*|\1|p' "$CFG" | head -n 1)"
    hpw="$(sed -n 's|.*erpx_local_holding_app:\([^@]*\)@127\.0\.0\.1:5432/erpx_local_holding.*|\1|p' "$CFG" | head -n 1)"
    hexpw "$cpw" || die "secrets file missing and control password not recoverable as 64 hex chars from $CFG; refusing to overwrite it"
    hexpw "$hpw" || die "secrets file missing and holding password not recoverable as 64 hex chars from $CFG; refusing to overwrite it"
    sec_msg="RECOVERED: passwords extracted from existing $CFG into $SEC (0600)"
  else
    cpw="$(openssl rand -hex 32)"
    hpw="$(openssl rand -hex 32)"
    sec_msg="WROTE: $SEC (0600, values never printed)"
  fi
  stmp="$SEC.tmp.$$"
  rm -f "$stmp"
  {
    printf 'ERPX_LOCAL_CONTROL_PASSWORD=%s\n' "$cpw"
    printf 'ERPX_LOCAL_HOLDING_PASSWORD=%s\n' "$hpw"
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
wait_ready

mkrole "$CTL_ROLE" "$cpw"
mkrole "$HLD_ROLE" "$hpw"
mkdb "$CTL_DB" "$CTL_ROLE"
mkdb "$HLD_DB" "$HLD_ROLE"
vlogin "$CTL_ROLE" "$cpw" || die "role $CTL_ROLE cannot log in over TCP (127.0.0.1:5432) with the password in $SEC; the database role password has drifted, update it from $SEC (ALTER ROLE) or restore the matching secrets file"
vlogin "$HLD_ROLE" "$hpw" || die "role $HLD_ROLE cannot log in over TCP (127.0.0.1:5432) with the password in $SEC; the database role password has drifted, update it from $SEC (ALTER ROLE) or restore the matching secrets file"
printf 'VERIFIED: both roles log in over TCP; both databases owned by their roles\n'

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
  } > "$ctmp"
  chmod 600 "$ctmp"
  if ! ln "$ctmp" "$CFG"; then
    rm -f "$ctmp"
    die "config appeared during install; refusing to overwrite it: $CFG (re-run; existing config is always preserved)"
  fi
  rm -f "$ctmp"
  printf 'WROTE: %s (0600)\n' "$CFG"
fi

seed

mkdir -p "$PST_DIR"
ptmp="$(mktemp "$PST_DIR/.erpx-local-api-plist.XXXXXX")"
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
mv "$ptmp" "$PST"
printf 'WROTE: %s\n' "$PST"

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
