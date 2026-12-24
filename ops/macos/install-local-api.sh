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
LAN_TS=0
LAN_TS_KEY=""
DBPORT_RAW=""
READS=0
JOBS=1
BIN="/usr/local/bin/erpx-server"
LOAD=0
DRY=0
VER=0
REV=0
SEEN=""
EXPIRY=""
UN="$(id -un)"
GN="$(id -gn)"
U_ID="$(id -u)"
PBK=""
PMODE=""
POWNID=""
rb_note=""
was_loaded=0

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }
warn() { printf 'WARN: %s\n' "$*" >&2; }
xe() { printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g' -e 's/[\\&|]/\\&/g'; }
je() { printf '%s' "$1" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g'; }
sqesc() { printf '%s' "$1" | sed "s/'/''/g"; }
qi() { printf '"%s"' "$(printf '%s' "$1" | sed 's/"/""/g')"; }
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
ownp() {
  o="$(stat -c %u:%g "$1" 2>/dev/null || true)"
  case "$o" in
    ''|*[!0-9:]*) o="$(stat -f %u:%g "$1" 2>/dev/null || true)" ;;
  esac
  printf '%s' "$o"
}
physp() {
  local pp="$1" pre="" suf="" phys="" cand=""
  while [ "$pp" != "/" ] && [ "${pp%/}" != "$pp" ]; do pp="${pp%/}"; done
  [ -n "$pp" ] || pp="/"
  pre="$pp"
  while [ ! -d "$pre" ]; do
    case "$pre" in
      */*) suf="/${pre##*/}$suf"; pre="${pre%/*}"; [ -n "$pre" ] || pre="/" ;;
      *) suf="/$pre$suf"; pre="."; break ;;
    esac
  done
  phys="$(CDPATH= cd -- "$pre" 2>/dev/null && pwd -P || true)"
  [ -n "$phys" ] || return 1
  if [ -z "$suf" ]; then
    cand="$phys"
  elif [ "$phys" = "/" ]; then
    cand="$suf"
  else
    cand="$phys$suf"
  fi
  printf '%s' "$cand"
}
wok() {
  local wp="$1" wm="" wn=0 cwp="" cdh="" ldh=""
  while [ "$wp" != "/" ] && [ "${wp%/}" != "$wp" ]; do wp="${wp%/}"; done
  [ -d "$wp" ] && [ ! -L "$wp" ] || return 1
  wm="$(modep "$wp")"
  case "$wm" in
    ''|*[!0-7]*) return 1 ;;
  esac
  wn=$((8#$wm))
  [ $((wn & 8#022)) -eq 0 ] || return 1
  cwp="$(physp "$wp")" || return 1
  cdh="$(physp "$DH")" || return 1
  ldh="$DH"
  while [ "$ldh" != "/" ] && [ "${ldh%/}" != "$ldh" ]; do ldh="${ldh%/}"; done
  case "$cwp" in
    "$cdh"|"$cdh"/*) ;;
    *)
      case "$wp" in
        "$ldh"|"$ldh"/*) ;;
        *) return 0 ;;
      esac
      ;;
  esac
  case "$(ownp "$wp")" in
    "$U_ID":*) ;;
    *) return 1 ;;
  esac
}
wid() {
  local wi=""
  wi="$(stat -c '%d:%i' "$1" 2>/dev/null || true)"
  case "$wi" in
    ''|*[!0-9:]*) wi="$(stat -f '%d:%i' "$1" 2>/dev/null || true)" ;;
  esac
  printf '%s' "$wi"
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
  --lan-listen IP:PORT Opt-in LAN sharing listen (private IPv4 only; with --lan-tailscale a Tailscale 100.64/10 address)
  --lan-days N         LAN sharing expiry in days (requires --lan-listen)
  --lan-tailscale      Opt-in Tailscale LAN for one confirmed peer only (requires --lan-listen and --lan-tailscale-peer-nodekey)
  --lan-tailscale-peer-nodekey KEY Confirmed peer device identity: nodekey:<64 lowercase hex> (requires --lan-tailscale)
  --binary PATH        erpx-server binary (default: /usr/local/bin/erpx-server)
  --database-port N    Owned cluster port: 5432 (default) or ephemeral 49152-65535
  --read-databases     Also create separate control/holding read databases (4-DB setup)
  --jobs-roles         Also create jobs roles and databases-jobs.json in the data home (on by default)
  --label LABEL        LaunchAgent label (default: com.erpx.local-api)
  --plist-dir DIR      LaunchAgent plist directory (default: ~/Library/LaunchAgents)
  --web-bundle-dir DIR Web bundle root written as webBundleDir in private.json (optional; a clean-install pre-placed DH/web-bundle owned by you is adopted when omitted)
  --scanner-env K=V    Extra plist environment variable (repeatable)
  --preview-env K=V    Extra plist environment variable (repeatable)
  --load               Bootstrap the LaunchAgent after installing
  --dry-run            Print planned actions and rendered plist; change nothing
  --verify             Read-only checks of an existing install; change nothing
  --revoke-lan         Stamp lanRevokedAt=now (Unix seconds) in an existing owned config; atomic, no launchd/database/restart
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

ts_ip_ok() {
  case "$1" in
    100.6[4-9].*|100.[7-9][0-9].*|100.1[01][0-9].*|100.12[0-7].*) return 0 ;;
  esac
  return 1
}

ts_key_ok() {
  case "$1" in
    nodekey:*)
      ts_hex="${1#nodekey:}"
      ;;
    *) return 1 ;;
  esac
  [ "${#ts_hex}" = 64 ] || return 1
  case "$ts_hex" in
    *[!0-9a-f]*) return 1 ;;
  esac
  return 0
}

ts_verified() {
  local ts_bin="" ts_try
  if [ -n "${ERPX_TAILSCALE_PATH:-}" ] && [ -x "$ERPX_TAILSCALE_PATH" ]; then
    ts_bin="$ERPX_TAILSCALE_PATH"
  else
    for ts_try in /usr/local/bin/tailscale /opt/homebrew/bin/tailscale "/Applications/Tailscale.app/Contents/MacOS/Tailscale"; do
      if [ -x "$ts_try" ]; then ts_bin="$ts_try"; break; fi
    done
  fi
  [ -n "$ts_bin" ] || return 1
  ts_list="$("$ts_bin" ip -4 2>/dev/null)" || return 1
  while IFS= read -r ts_line; do
    if [ "$ts_line" = "$LAN_IP" ]; then
      return 0
    fi
  done <<EOF
$ts_list
EOF
  return 1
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
pownf() {
  [ -f "$1" ] && [ ! -L "$1" ] || return 1
  lintp "$1" >/dev/null 2>&1 || return 1
  [ "$(pex "$1" Label || true)" = "$LABEL" ] || return 1
  [ "$(pex "$1" ProgramArguments.0 || true)" = "$BIN" ] || return 1
  [ "$(pex "$1" ProgramArguments.1 || true)" = "local-api" ] || return 1
  [ "$(pex "$1" ProgramArguments.2 || true)" = "--local-config" ] || return 1
  [ "$(pex "$1" ProgramArguments.3 || true)" = "$CFG" ] || return 1
  [ "$(pex "$1" WorkingDirectory || true)" = "$DH" ] || return 1
}
pown() {
  pownf "$PST"
}
restorep() {
  local rtmp="" rrc=0 rmode="" rown=""
  [ -n "$PBK" ] || return 1
  if [ -L "$PST_DIR" ]; then
    warn "plist dir $PST_DIR is a symlink; refusing to restore $PBK through it to $PST (preserved copy kept at $PBK for manual recovery)"
    return 1
  fi
  if [ -L "$PBK" ] || [ ! -f "$PBK" ]; then
    warn "preserved plist $PBK is missing or a symlink; refusing to restore it to $PST"
    return 1
  fi
  if ! pownf "$PBK"; then
    warn "preserved plist $PBK no longer validates as this install's plist; refusing to restore it to $PST (preserved copy kept at $PBK)"
    return 1
  fi
  if [ -L "$PST" ]; then
    warn "$PST is a symlink; refusing to restore over it (preserved copy kept at $PBK for manual recovery)"
    return 1
  fi
  if [ -e "$PST" ] && [ ! -f "$PST" ]; then
    warn "$PST exists and is not a regular file; refusing to restore over it (preserved copy kept at $PBK for manual recovery)"
    return 1
  fi
  if ! rtmp="$(mktemp "$PST_DIR/.$LABEL.plist.XXXXXX")"; then
    warn "could not create a temporary plist in $PST_DIR to restore $PBK (preserved copy kept at $PBK)"
    return 1
  fi
  if ! cp -p "$PBK" "$rtmp"; then
    rm -f "$rtmp"
    warn "could not copy preserved plist $PBK for restore to $PST (preserved copy kept at $PBK)"
    return 1
  fi
  lintp "$rtmp" >/dev/null 2>&1 || rrc=$?
  if [ "$rrc" = 1 ]; then
    rm -f "$rtmp"
    warn "preserved plist copy $rtmp does not parse; refusing to install it as $PST (preserved copy kept at $PBK)"
    return 1
  fi
  rmode="$PMODE"
  [ -n "$rmode" ] || rmode="$(modep "$PBK")"
  if [ -n "$rmode" ] && ! chmod "$rmode" "$rtmp"; then
    rm -f "$rtmp"
    warn "could not set mode $rmode on restored plist copy $rtmp (preserved copy kept at $PBK for manual recovery)"
    return 1
  fi
  rown="$POWNID"
  [ -n "$rown" ] || rown="$(ownp "$PBK")"
  if [ -n "$rown" ] && ! chown "$rown" "$rtmp" 2>/dev/null; then
    warn "could not set ownership $rown on restored plist copy $rtmp; restoring with installer ownership (preserved copy kept at $PBK for manual recovery)"
  fi
  if [ -L "$PST" ]; then
    rm -f "$rtmp"
    warn "$PST became a symlink during restore; refusing to overwrite it (preserved copy kept at $PBK for manual recovery)"
    return 1
  fi
  if [ -e "$PST" ] && ! pownf "$PST"; then
    rm -f "$rtmp"
    warn "$PST changed during restore and no longer validates as this install's plist; refusing to overwrite it (preserved copy kept at $PBK for manual recovery)"
    return 1
  fi
  if ! mv "$rtmp" "$PST"; then
    rm -f "$rtmp"
    warn "could not publish restored plist to $PST (preserved copy kept at $PBK for manual recovery)"
    return 1
  fi
  printf 'RESTORED: %s from preserved plist %s\n' "$PST" "$PBK"
}
lown() {
  command -v launchctl >/dev/null 2>&1 || return 1
  lout="$(launchctl print "gui/$U_ID/$LABEL" 2>/dev/null)" || return 1
  lpath="$(printf '%s\n' "$lout" | sed -n 's/^[[:space:]]*path = //p' | head -n 1)" || true
  [ "$lpath" = "$PST" ] || return 1
  lprog="$(printf '%s\n' "$lout" | sed -n 's/^[[:space:]]*program = //p' | head -n 1)" || true
  [ "$lprog" = "$BIN" ] || return 1
  printf '%s\n' "$lout" | sed 's/^[[:space:]]*//' | grep -A1 -Fx -- "--local-config" | grep -Fxq -- "$CFG" || return 1
}
pok() { agent_loaded && lown && has_table; }
kpbk() {
  if [ -n "$PBK" ]; then
    printf 'KEPT: preserved previous plist %s; to roll back run: launchctl bootout gui/%s/%s; cp "%s" "%s"; launchctl bootstrap gui/%s "%s"\n' "$PBK" "$U_ID" "$LABEL" "$PBK" "$PST" "$U_ID" "$PST"
    printf 'KEPT: rollback is plist-only; this installer does not preserve, install or restore the server binary %s or config %s, and does not undo database migrations applied at first start (replace the binary manually to roll back)\n' "$BIN" "$CFG"
  else
    warn "no preserved previous plist exists (fresh install; nothing to roll back to)"
  fi
}
discp() {
  if [ -n "$PBK" ]; then
    rm -f "$PBK"
    printf 'DISCARDED: preserved plist %s (previous install no longer needed)\n' "$PBK"
    PBK=""
  fi
  PMODE=""
  POWNID=""
}
rollbk() {
  local rbb=1 rbn=0
  local rbo="rollback is plist-only; this installer does not preserve, install or restore the server binary $BIN or config $CFG, and does not undo database migrations applied at first start"
  rb_note="no previous plist was preserved"
  if [ -z "$PBK" ]; then
    if agent_loaded && lown; then
      if launchctl bootout "gui/$U_ID/$LABEL" >/dev/null 2>&1; then
        rb_note="no previous version was preserved (fresh install); booted out the failed agent"
      else
        rb_note="no previous version was preserved (fresh install); the failed agent could not be booted out and is still loaded"
      fi
    elif agent_loaded; then
      rb_note="no previous version was preserved (fresh install); gui/$U_ID/$LABEL is loaded but does not match this install and is still loaded"
    else
      rb_note="no previous version was preserved; nothing was loaded to roll back"
    fi
    return 0
  fi
  rb_note="preserved previous plist kept for manual recovery"
  if agent_loaded && lown; then
    if ! launchctl bootout "gui/$U_ID/$LABEL" >/dev/null 2>&1; then
      rbb=0
    fi
  fi
  if ! restorep; then
    rb_note="could not restore the preserved plist (kept at $PBK for manual recovery)"
    return 0
  fi
  rb_note="previous plist restored to $PST"
  if [ "$rbb" = 0 ] && agent_loaded; then
    rb_note="previous plist restored to $PST but the failed-upgrade agent could not be booted out and is still loaded from the new plist in memory; preserved copy kept at $PBK for manual recovery"
    return 0
  fi
  if agent_loaded && ! lown; then
    rb_note="previous plist restored to $PST but gui/$U_ID/$LABEL is loaded and does not match this install; preserved copy kept at $PBK for manual recovery"
    return 0
  fi
  if [ "$was_loaded" = 0 ]; then
    discp
    rb_note="previous plist restored to $PST (agent was not loaded before the upgrade); $rbo"
    return 0
  fi
  if ! agent_loaded; then
    launchctl bootstrap "gui/$U_ID" "$PST" >/dev/null 2>&1 || true
  fi
  if agent_loaded && lown; then
    while [ "$rbn" -lt 30 ] && ! pok; do
      rbn=$((rbn + 1))
      sleep 1
    done
  fi
  if pok; then
    printf 'RELOADED: previous plist %s via launchctl bootstrap after rollback\n' "$PST"
    discp
    rb_note="previous plist restored and reloaded ($rbo)"
  else
    rb_note="previous plist restored to $PST but the reloaded agent did not verify (rollback bootstrap failed, the loaded agent does not match this install, or its service did not become ready); preserved copy kept at $PBK for manual recovery"
  fi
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
  psql -h "$SOCK" -p "$DBPORT" -U postgres -d "$CTL_DB" -v ON_ERROR_STOP=1 -c "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES('h001','local','Local','HOLDING_H001_DB','HOLDING_H001_READ_DB','HOLDING_H001_FILES','active') ON CONFLICT(holding_id) DO NOTHING" || return 1
  printf 'SEEDED: holding_bindings h001/local in %s (idempotent)\n' "$CTL_DB"
}

has_mig() {
  local t=""
  t="$(psql -h "$SOCK" -p "$DBPORT" -U postgres -d "$1" -tAc "SELECT 1 FROM information_schema.tables WHERE table_name='erpx_migrations'" 2>/dev/null || true)"
  [ "$t" = "1" ]
}

grant_jobs() {
  psql --no-psqlrc -h "$SOCK" -p "$DBPORT" -U postgres -d postgres -v ON_ERROR_STOP=1 -c "GRANT CONNECT ON DATABASE $(qi "$1") TO $(qi "$2")" >/dev/null || return 1
  if ! has_mig "$1"; then
    printf 'DEFERRED: jobs schema grants on %s for %s (erpx_migrations absent; granted after first server start and on re-run)\n' "$1" "$2"
    return 0
  fi
  {
    printf 'BEGIN;\n'
    printf 'GRANT USAGE ON SCHEMA public TO %s;\n' "$(qi "$2")"
    printf 'GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA public TO %s;\n' "$(qi "$2")"
    printf 'GRANT USAGE,SELECT ON ALL SEQUENCES IN SCHEMA public TO %s;\n' "$(qi "$2")"
    printf 'GRANT SELECT ON erpx_migrations TO %s;\n' "$(qi "$2")"
    printf '%s\n' "SELECT format('REVOKE INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON public.workspace_document_activation_grants FROM %I', :'gjrole') WHERE to_regclass('public.workspace_document_activation_grants') IS NOT NULL \gexec"
    printf '%s\n' "SELECT format('REVOKE GRANT OPTION FOR ALL PRIVILEGES ON TABLE public.workspace_document_activation_grants FROM %I', :'gjrole') WHERE to_regclass('public.workspace_document_activation_grants') IS NOT NULL \gexec"
    printf '%s\n' "SELECT format('REVOKE INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER, MAINTAIN ON public.crm_vip_reward_grants FROM %I', :'gjrole') WHERE to_regclass('public.crm_vip_reward_grants') IS NOT NULL \gexec"
    printf '%s\n' "SELECT format('REVOKE GRANT OPTION FOR ALL PRIVILEGES ON TABLE public.crm_vip_reward_grants FROM %I', :'gjrole') WHERE to_regclass('public.crm_vip_reward_grants') IS NOT NULL \gexec"
    printf 'COMMIT;\n'
  } | psql --no-psqlrc -h "$SOCK" -p "$DBPORT" -U postgres -d "$1" -v ON_ERROR_STOP=1 -v gjrole="$2" >/dev/null || return 1
  printf 'GRANTED: jobs grants for %s on %s (CONNECT, USAGE, DML on tables/sequences, SELECT erpx_migrations; activation-grant and crm-vip-reward-grant privileges revoked when present)\n' "$2" "$1"
}

grant_jobs_all() {
  [ "$JOBS" = 1 ] || return 0
  grant_jobs "$CTL_DB" "$CTL_JOBS_ROLE" || return 1
  grant_jobs "$HLD_DB" "$HLD_JOBS_ROLE" || return 1
  if [ "$RC" = 1 ]; then
    grant_jobs "$CTL_READ_DB" "$CTL_READ_JOBS_ROLE" || return 1
  fi
  if [ "$RH" = 1 ]; then
    grant_jobs "$HLD_READ_DB" "$HLD_READ_JOBS_ROLE" || return 1
  fi
}
if [ "${ERPX_PBK_SELFTEST:-}" = 1 ]; then
  st_tmp="${TMPDIR:-/tmp}"
  case "$st_tmp" in
    /*) ;;
    *) printf 'SELFTEST: install-local-api FAIL (TMPDIR must be an absolute path: %s)\n' "$st_tmp" >&2; exit 1 ;;
  esac
  st_tmp="${st_tmp%/}"
  [ -n "$st_tmp" ] || st_tmp="/"
  [ -d "$st_tmp" ] || { printf 'SELFTEST: install-local-api FAIL (TMPDIR is not an existing directory: %s)\n' "$st_tmp" >&2; exit 1; }
  st_tmp_phys="$(CDPATH= cd -- "$st_tmp" 2>/dev/null && pwd -P || true)"
  [ -n "$st_tmp_phys" ] || { printf 'SELFTEST: install-local-api FAIL (could not resolve TMPDIR: %s)\n' "$st_tmp" >&2; exit 1; }
  st_root="$(mktemp -d "$st_tmp_phys/erpx-pbk-selftest.XXXXXX" 2>/dev/null || true)"
  case "$st_root" in
    "$st_tmp_phys"/erpx-pbk-selftest.*) ;;
    *) printf 'SELFTEST: install-local-api FAIL (mktemp -d returned unexpected path: %s)\n' "${st_root:-none}" >&2; exit 1 ;;
  esac
  [ -d "$st_root" ] && [ ! -L "$st_root" ] || { printf 'SELFTEST: install-local-api FAIL (selftest directory is not a real directory: %s)\n' "$st_root" >&2; exit 1; }
  chmod 700 "$st_root" || { printf 'SELFTEST: install-local-api FAIL (could not secure selftest directory: %s)\n' "$st_root" >&2; exit 1; }
  [ "$(modep "$st_root")" = "700" ] || { printf 'SELFTEST: install-local-api FAIL (selftest directory mode is not 0700: %s)\n' "$st_root" >&2; exit 1; }
  case "$(ownp "$st_root")" in
    "$U_ID":*) ;;
    *) printf 'SELFTEST: install-local-api FAIL (selftest directory is not owned by uid %s: %s)\n' "$U_ID" "$st_root" >&2; exit 1 ;;
  esac
  st_cleanup() {
    case "${st_root:-}" in
      "$st_tmp_phys"/erpx-pbk-selftest.*)
        if [ -d "$st_root" ] && [ ! -L "$st_root" ]; then
          rm -rf -- "$st_root"
        fi ;;
    esac
  }
  trap st_cleanup EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  st_home="$st_root/home-home"
  mkdir -m 700 "$st_home" || { printf 'SELFTEST: install-local-api FAIL (could not create isolated HOME under %s)\n' "$st_root" >&2; exit 1; }
  st_stub="$st_root/stub-bin"
  mkdir -m 700 "$st_stub" || { printf 'SELFTEST: install-local-api FAIL (could not create stub bin under %s)\n' "$st_root" >&2; exit 1; }
  for st_tool in launchctl psql nc curl wget; do
    printf '#!/bin/sh\nexit 1\n' > "$st_stub/$st_tool"
    chmod 700 "$st_stub/$st_tool"
  done
  PST="$st_root/$LABEL.plist"
  PST_DIR="$st_root/LaunchAgents"
  CFG="$st_root/private.json"
  SOCK="$st_root"
  DBPORT=5432
  CTL_DB="erpx_control"
  HLD_DB="erpx_holding"
  CTL_JOBS_ROLE="erpx_jobs"
  HLD_JOBS_ROLE="erpx_holding_jobs"
  CTL_READ_DB="erpx_control_read"
  HLD_READ_DB="erpx_holding_read"
  CTL_READ_JOBS_ROLE="erpx_read_jobs"
  HLD_READ_JOBS_ROLE="erpx_holding_read_jobs"
  ST_LOAD=0
  ST_BOOTFAIL=0
  ST_BOOTSTRAPFAIL=0
  ST_PROG="$BIN"
  ST_TABLE=0
  ST_SEED=0
  ST_GRANT=1
  stf=0
  launchctl() {
    case "${1:-}" in
      bootout)
        if [ "$ST_BOOTFAIL" = 1 ]; then
          return 1
        fi
        ST_LOAD=0
        return 0
        ;;
      bootstrap)
        if [ "$ST_BOOTSTRAPFAIL" = 1 ]; then
          return 1
        fi
        ST_LOAD=1
        return 0
        ;;
    esac
    if [ "$ST_LOAD" != 1 ]; then
      return 1
    fi
    printf 'path = %s\nprogram = %s\n' "$PST" "$ST_PROG"
    printf '\t--local-config\n%s\n' "$CFG"
  }
  psql() {
    case "$*" in
      *INSERT*) if [ "$ST_SEED" != 1 ]; then return 1; fi ;;
      *GRANT\ CONNECT*) if [ "$ST_GRANT" != 1 ]; then return 1; fi ;;
      *holding_bindings*|*erpx_migrations*) if [ "$ST_TABLE" = 1 ]; then printf '1\n'; fi ;;
    esac
    case "$*" in
      *gjrole=*)
        local st_sql=""
        st_sql="$(cat)"
        case "$st_sql" in
          *"REVOKE INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON public.workspace_document_activation_grants FROM %I"*) ;;
          *) return 1 ;;
        esac
        case "$st_sql" in
          *"REVOKE GRANT OPTION FOR ALL PRIVILEGES ON TABLE public.workspace_document_activation_grants FROM %I"*) ;;
          *) return 1 ;;
        esac
        case "$st_sql" in
          *"to_regclass('public.workspace_document_activation_grants') IS NOT NULL"*) ;;
          *) return 1 ;;
        esac
        case "$st_sql" in
          *"REVOKE INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER, MAINTAIN ON public.crm_vip_reward_grants FROM %I"*) ;;
          *) return 1 ;;
        esac
        case "$st_sql" in
          *"REVOKE GRANT OPTION FOR ALL PRIVILEGES ON TABLE public.crm_vip_reward_grants FROM %I"*) ;;
          *) return 1 ;;
        esac
        case "$st_sql" in
          *"to_regclass('public.crm_vip_reward_grants') IS NOT NULL"*) ;;
          *) return 1 ;;
        esac
        [ "$(printf '%s\n' "$st_sql" | grep -cF '\gexec')" = "4" ] || return 1
        ;;
    esac
    return 0
  }
  nc() { return 1; }
  st_run() {
    env ERPX_PBK_SELFTEST=0 ERPX_DEV_WORKSPACE_KEY= HOME="$st_home" TMPDIR="$st_root" PATH="$st_stub:$PATH" bash "$0" "$@" 2>&1
  }
  ST_LOAD=1
  ST_PROG="/wrong/erpx-server"
  ST_TABLE=1
  if pok; then stf=$((stf + 1)); fi
  ST_PROG="$BIN"
  ST_TABLE=0
  if pok; then stf=$((stf + 1)); fi
  ST_TABLE=1
  if ! pok; then stf=$((stf + 1)); fi
  ST_LOAD=0
  if pok; then stf=$((stf + 1)); fi
  PBK="$st_root/$LABEL.plist.bak"
  sout="$(kpbk)"
  case "$sout" in
    *KEPT*"$PBK"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  ST_LOAD=1
  ST_TABLE=1
  ST_SEED=0
  src=0
  seed >/dev/null 2>&1 || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  ST_SEED=1
  src=0
  seed >/dev/null 2>&1 || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  ST_GRANT=0
  JOBS=1
  RC=0
  RH=0
  src=0
  grant_jobs_all >/dev/null 2>&1 || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  ST_GRANT=1
  src=0
  grant_jobs_all >/dev/null 2>&1 || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  st_sv_BIN="$BIN"
  st_sv_DH="$DH"
  st_sv_CFG="$CFG"
  st_sv_PST="$PST"
  st_sv_PSTD="$PST_DIR"
  st_sv_PBK="$PBK"
  st_sv_PM="$PMODE"
  st_sv_PO="$POWNID"
  st_sv_HC="${have_cfg:-}"
  BIN="$st_root/erpx-server"
  DH="$st_root/upg-home"
  CFG="$DH/private.json"
  PST_DIR="$st_root/LaunchAgents"
  PST="$PST_DIR/$LABEL.plist"
  mkdir -m 700 "$DH" "$PST_DIR"
  printf 'old-binary\n' > "$BIN"
  chmod 755 "$BIN"
  printf '{"old":1}\n' > "$CFG"
  chmod 600 "$CFG"
  have_cfg=1
  was_loaded=0
  PMODE=""
  POWNID=""
  st_upg_done=""
  st_upg_skip=""
  st_plist() {
    python3 -c 'import plistlib,sys; d={"Label":sys.argv[2],"ProgramArguments":[sys.argv[3],"local-api","--local-config",sys.argv[4]],"WorkingDirectory":sys.argv[5]}; d.update({"EnvironmentVariables":{"ERPX_UPGRADE":sys.argv[6]}}) if sys.argv[6] else None; plistlib.dump(d, open(sys.argv[1],"wb"), fmt=plistlib.FMT_XML)' "$1" "$LABEL" "$BIN" "$CFG" "$DH" "${2:-}" || stf=$((stf + 1))
    chmod 600 "$1"
  }
  if python3 -c pass >/dev/null 2>&1; then
    printf 'new-binary\n' > "$st_root/erpx-target"
    chmod 755 "$st_root/erpx-target"
    rm -f "$BIN"
    ln -s "$st_root/erpx-target" "$BIN"
    printf '{"new":2}\n' > "$CFG"
    chmod 600 "$CFG"
    st_plist "$PST_DIR/old.plist" ""
    PBK="$PST_DIR/old.plist"
    PMODE=""
    POWNID=""
    st_plist "$PST" "new"
    ST_LOAD=0
    ST_BOOTFAIL=0
    was_loaded=0
    src=0
    rollbk >/dev/null 2>&1 || src=$?
    if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
    if [ ! -L "$BIN" ]; then stf=$((stf + 1)); fi
    if ! grep -q 'new-binary' "$BIN"; then stf=$((stf + 1)); fi
    if ! grep -q '"new":2' "$CFG"; then stf=$((stf + 1)); fi
    if grep -q 'ERPX_UPGRADE' "$PST"; then stf=$((stf + 1)); fi
    if [ -n "$PBK" ]; then stf=$((stf + 1)); fi
    case "$rb_note" in
      *"previous plist restored to $PST (agent was not loaded before the upgrade); rollback is plist-only"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    st_upg_done="$st_upg_done rb1"
    rm -f "$BIN"
    printf 'new-binary\n' > "$BIN"
    chmod 755 "$BIN"
    st_plist "$PST_DIR/old.plist" ""
    PBK="$PST_DIR/old.plist"
    PMODE=""
    POWNID=""
    st_plist "$PST" "newer"
    ST_LOAD=1
    ST_PROG="$BIN"
    ST_BOOTFAIL=0
    was_loaded=1
    src=0
    rollbk >/dev/null 2>&1 || src=$?
    if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
    if [ "$ST_LOAD" != 1 ]; then stf=$((stf + 1)); fi
    if grep -q 'ERPX_UPGRADE' "$PST"; then stf=$((stf + 1)); fi
    if [ -n "$PBK" ]; then stf=$((stf + 1)); fi
    case "$rb_note" in
      *"previous plist restored and reloaded (rollback is plist-only"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    st_upg_done="$st_upg_done rb2"
    st_plist "$PST_DIR/old.plist" ""
    PBK="$PST_DIR/old.plist"
    PMODE=""
    POWNID=""
    st_plist "$PST" "newest"
    ST_LOAD=1
    ST_PROG="$BIN"
    ST_BOOTFAIL=1
    was_loaded=1
    src=0
    rollbk >/dev/null 2>&1 || src=$?
    if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
    if [ "$ST_LOAD" != 1 ]; then stf=$((stf + 1)); fi
    if grep -q 'ERPX_UPGRADE' "$PST"; then stf=$((stf + 1)); fi
    if [ -z "$PBK" ] || [ ! -f "$PBK" ]; then stf=$((stf + 1)); fi
    case "$rb_note" in
      *"could not be booted out"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    st_upg_done="$st_upg_done rb3"
    ST_BOOTFAIL=0
    discp >/dev/null 2>&1
    st_plist "$PST" "badpbk"
    PBK="$PST_DIR/missing.plist"
    PMODE=""
    POWNID=""
    ST_LOAD=1
    ST_PROG="$BIN"
    ST_BOOTFAIL=0
    was_loaded=1
    src=0
    rollbk >/dev/null 2>&1 || src=$?
    if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
    if [ "$ST_LOAD" != 0 ]; then stf=$((stf + 1)); fi
    if ! grep -q 'ERPX_UPGRADE' "$PST"; then stf=$((stf + 1)); fi
    if [ "$PBK" != "$PST_DIR/missing.plist" ]; then stf=$((stf + 1)); fi
    case "$rb_note" in
      *"could not restore the preserved plist"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    st_upg_done="$st_upg_done rb4"
    st_plist "$PST_DIR/old.plist" ""
    PBK="$PST_DIR/old.plist"
    PMODE=""
    POWNID=""
    st_plist "$PST" "newest2"
    ST_LOAD=1
    ST_PROG="$BIN"
    ST_BOOTFAIL=0
    ST_TABLE=0
    was_loaded=1
    sleep() { :; }
    src=0
    rollbk >/dev/null 2>&1 || src=$?
    unset -f sleep
    if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
    if [ "$ST_LOAD" != 1 ]; then stf=$((stf + 1)); fi
    if grep -q 'ERPX_UPGRADE' "$PST"; then stf=$((stf + 1)); fi
    if [ -z "$PBK" ] || [ ! -f "$PBK" ]; then stf=$((stf + 1)); fi
    case "$rb_note" in
      *"did not verify"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    ST_TABLE=1
    st_upg_done="$st_upg_done rb5"
    PBK=""
    PMODE=""
    POWNID=""
    ST_LOAD=1
    ST_PROG="/wrong/erpx-server"
    ST_BOOTFAIL=0
    was_loaded=0
    src=0
    rollbk >/dev/null 2>&1 || src=$?
    if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
    if [ "$ST_LOAD" != 1 ]; then stf=$((stf + 1)); fi
    case "$rb_note" in
      *"does not match this install and is still loaded"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$rb_note" in
      *"nothing was loaded"*) stf=$((stf + 1)) ;;
      *) ;;
    esac
    st_upg_done="$st_upg_done rb6"
    st_plist "$PST_DIR/old.plist" ""
    PBK="$PST_DIR/old.plist"
    PMODE=""
    POWNID=""
    st_plist "$PST" "newest3"
    ST_LOAD=1
    ST_PROG="/wrong/erpx-server"
    ST_BOOTFAIL=0
    was_loaded=0
    src=0
    rollbk >/dev/null 2>&1 || src=$?
    if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
    if [ "$ST_LOAD" != 1 ]; then stf=$((stf + 1)); fi
    if grep -q 'ERPX_UPGRADE' "$PST"; then stf=$((stf + 1)); fi
    if [ -z "$PBK" ] || [ ! -f "$PBK" ]; then stf=$((stf + 1)); fi
    case "$rb_note" in
      *"does not match this install; preserved copy kept at $PBK"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    st_upg_done="$st_upg_done rb7"
    PBK=""
    PMODE=""
    POWNID=""
    ST_LOAD=1
    ST_PROG="$BIN"
    ST_BOOTFAIL=0
    was_loaded=0
    src=0
    rollbk >/dev/null 2>&1 || src=$?
    if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
    if [ "$ST_LOAD" != 0 ]; then stf=$((stf + 1)); fi
    if [ -n "$PBK" ]; then stf=$((stf + 1)); fi
    case "$rb_note" in
      *"no previous version was preserved (fresh install); booted out the failed agent"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    st_upg_done="$st_upg_done rb8"
    PBK=""
    PMODE=""
    POWNID=""
    ST_LOAD=1
    ST_PROG="$BIN"
    ST_BOOTFAIL=1
    was_loaded=0
    src=0
    rollbk >/dev/null 2>&1 || src=$?
    ST_BOOTFAIL=0
    if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
    if [ "$ST_LOAD" != 1 ]; then stf=$((stf + 1)); fi
    if [ -n "$PBK" ]; then stf=$((stf + 1)); fi
    case "$rb_note" in
      *"no previous version was preserved (fresh install); the failed agent could not be booted out and is still loaded"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    st_upg_done="$st_upg_done rb9"
    PBK=""
    PMODE=""
    POWNID=""
    ST_LOAD=0
    ST_PROG="$BIN"
    ST_BOOTFAIL=0
    was_loaded=0
    src=0
    rollbk >/dev/null 2>&1 || src=$?
    if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
    if [ "$ST_LOAD" != 0 ]; then stf=$((stf + 1)); fi
    if [ -n "$PBK" ]; then stf=$((stf + 1)); fi
    case "$rb_note" in
      *"no previous version was preserved; nothing was loaded to roll back"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$rb_note" in
      *"booted out the failed agent"*) stf=$((stf + 1)) ;;
      *) ;;
    esac
    st_upg_done="$st_upg_done rb10"
    st_plist "$PST_DIR/old.plist" ""
    PBK="$PST_DIR/old.plist"
    PMODE=""
    POWNID=""
    st_plist "$PST" "newest4"
    ST_LOAD=1
    ST_PROG="$BIN"
    ST_BOOTFAIL=0
    ST_BOOTSTRAPFAIL=1
    ST_TABLE=1
    was_loaded=1
    src=0
    rollbk >/dev/null 2>&1 || src=$?
    ST_BOOTSTRAPFAIL=0
    if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
    if [ "$ST_LOAD" != 0 ]; then stf=$((stf + 1)); fi
    if grep -q 'ERPX_UPGRADE' "$PST"; then stf=$((stf + 1)); fi
    if [ -z "$PBK" ] || [ ! -f "$PBK" ]; then stf=$((stf + 1)); fi
    case "$rb_note" in
      *"previous plist restored to $PST but the reloaded agent did not verify (rollback bootstrap failed"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    st_upg_done="$st_upg_done rb11"
    ST_PROG="$BIN"
    discp >/dev/null 2>&1
    ST_LOAD=0
    was_loaded=0
    PBK=""
  else
    st_upg_skip="rb1 rb2 rb3 rb4 rb5 rb6 rb7 rb8 rb9 rb10 rb11"
    ST_LOAD=0
    was_loaded=0
  fi
  discp >/dev/null 2>&1
  ST_BOOTFAIL=0
  BIN="$st_sv_BIN"
  DH="$st_sv_DH"
  CFG="$st_sv_CFG"
  PST="$st_sv_PST"
  PST_DIR="$st_sv_PSTD"
  PBK="$st_sv_PBK"
  PMODE="$st_sv_PM"
  POWNID="$st_sv_PO"
  have_cfg="$st_sv_HC"
  was_loaded=0
  rdh="$st_root/home"
  rcfg="$rdh/private.json"
  rbak="$st_root/before.json"
  mkdir -m 700 "$rdh"
  cat > "$rcfg" <<EOF
{"listen":"127.0.0.1:3320","dataHome":"$rdh","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"$rdh/lan.crt","lanTlsKey":"$rdh/lan.key","lanExpiresAt":4102444800}
EOF
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"REVOKED: stamped lanRevokedAt="*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  if ! grep -Eq '"lanRevokedAt": *[0-9]+' "$rcfg"; then stf=$((stf + 1)); fi
  cp "$rcfg" "$rbak"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"ALREADY REVOKED:"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
  cat > "$rcfg" <<EOF
{"listen":"127.0.0.1:3320","dataHome":"$rdh","lanSharing":true}
EOF
  chmod 600 "$rcfg"
  cp "$rcfg" "$rbak"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
  cat > "$rcfg" <<EOF
{"listen":"127.0.0.1:3320","dataHome":"$rdh","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"$rdh/lan.crt","lanTlsKey":"$rdh/lan.key","lanExpiresAt":-1}
EOF
  chmod 600 "$rcfg"
  cp "$rcfg" "$rbak"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
  cat > "$rcfg" <<EOF
{"listen":"127.0.0.1:3320","dataHome":"$rdh","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"$rdh/lan.crt","lanTlsKey":"$rdh/lan.key","lanExpiresAt":4102444800,"lanRevokedAt":1700000000}
EOF
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --verify --data-home "$rdh")" || src=$?
  case "$sout" in
    *"REVOKED (lanRevokedAt=1700000000)"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  case "$sout" in
    *"OK: config enables LAN sharing"*) stf=$((stf + 1)) ;;
  esac
  cat > "$rcfg" <<EOF
{"listen":"127.0.0.1:3320","dataHome":"$rdh","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"$rdh/lan.crt","lanTlsKey":"$rdh/lan.key","lanExpiresAt":4102444800,"lanRevokedAt":1.5}
EOF
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --verify --data-home "$rdh")" || src=$?
  case "$sout" in
    *"FAIL: config lanRevokedAt is malformed"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  case "$sout" in
    *"WARN: config LAN sharing is REVOKED"*) stf=$((stf + 1)) ;;
  esac
  cat > "$rcfg" <<EOF
{"listen":"127.0.0.1:3320","dataHome":"$rdh","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"$rdh/lan.crt","lanTlsKey":"$rdh/lan.key","lanExpiresAt":-1}
EOF
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --verify --data-home "$rdh")" || src=$?
  case "$sout" in
    *"FAIL: config lanExpiresAt is malformed"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  cat > "$rcfg" <<EOF
{"listen":"127.0.0.1:3320","dataHome":"$rdh","lanRevokedAt":1700000000}
EOF
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --verify --data-home "$rdh")" || src=$?
  case "$sout" in
    *"FAIL: config lanRevokedAt is present while LAN sharing is off"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  cat > "$rcfg" <<EOF
{"listen":"127.0.0.1:3320","dataHome":"$rdh","lanExpiresAt":"soon"}
EOF
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --verify --data-home "$rdh")" || src=$?
  case "$sout" in
    *"FAIL: config lanExpiresAt is present while LAN sharing is off"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  for bad in 'true' '1.5' '1.0' '1e3' '-1' '18446744073709551616' '"1700000000"' '[1]' '{"x":1}'; do
    printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":4102444800,"lanRevokedAt":%s}\n' "$rdh" "$rdh" "$rdh" "$bad" > "$rcfg"
    chmod 600 "$rcfg"
    src=0
    sout="$(st_run --verify --data-home "$rdh")" || src=$?
    case "$sout" in
      *"FAIL: config lanRevokedAt is malformed"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"WARN: config LAN sharing is REVOKED"*) stf=$((stf + 1)) ;;
      *"OK: config enables LAN sharing"*) stf=$((stf + 1)) ;;
    esac
  done
  for good in '0' '1700000000' '18446744073709551615'; do
    printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":4102444800,"lanRevokedAt":%s}\n' "$rdh" "$rdh" "$rdh" "$good" > "$rcfg"
    chmod 600 "$rcfg"
    src=0
    sout="$(st_run --verify --data-home "$rdh")" || src=$?
    case "$sout" in
      *"REVOKED (lanRevokedAt=$good)"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"FAIL: config lanRevokedAt is malformed"*) stf=$((stf + 1)) ;;
    esac
  done
  for bad in 'true' '1.5' '1.0' '-1' '18446744073709551616' '"4102444800"'; do
    printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":%s}\n' "$rdh" "$rdh" "$rdh" "$bad" > "$rcfg"
    chmod 600 "$rcfg"
    src=0
    sout="$(st_run --verify --data-home "$rdh")" || src=$?
    case "$sout" in
      *"FAIL: config lanExpiresAt is malformed"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
  done
  printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":18446744073709551615}\n' "$rdh" "$rdh" "$rdh" > "$rcfg"
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --verify --data-home "$rdh")" || src=$?
  case "$sout" in
    *"OK: config enables LAN sharing"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  case "$sout" in
    *"FAIL: config lanExpiresAt is malformed"*) stf=$((stf + 1)) ;;
    *"FAIL: config lanRevokedAt is malformed"*) stf=$((stf + 1)) ;;
  esac
  printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":null,"lanRevokedAt":null}\n' "$rdh" "$rdh" "$rdh" > "$rcfg"
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --verify --data-home "$rdh")" || src=$?
  case "$sout" in
    *"OK: config enables LAN sharing"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  case "$sout" in
    *"WARN: config LAN sharing is REVOKED"*) stf=$((stf + 1)) ;;
    *"FAIL: config lanRevokedAt is malformed"*) stf=$((stf + 1)) ;;
    *"FAIL: config lanExpiresAt is malformed"*) stf=$((stf + 1)) ;;
  esac
  printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanExpiresAt":null,"lanRevokedAt":null}\n' "$rdh" > "$rcfg"
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --verify --data-home "$rdh")" || src=$?
  case "$sout" in
    *"OK: config does not enable LAN sharing"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  case "$sout" in
    *"FAIL: config lanRevokedAt is present while LAN sharing is off"*) stf=$((stf + 1)) ;;
    *"FAIL: config lanExpiresAt is present while LAN sharing is off"*) stf=$((stf + 1)) ;;
  esac
  for bad in 'true' '1.5' '18446744073709551616'; do
    printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanRevokedAt":%s}\n' "$rdh" "$bad" > "$rcfg"
    chmod 600 "$rcfg"
    src=0
    sout="$(st_run --verify --data-home "$rdh")" || src=$?
    case "$sout" in
      *"FAIL: config lanRevokedAt is present while LAN sharing is off"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanExpiresAt":%s}\n' "$rdh" "$bad" > "$rcfg"
    chmod 600 "$rcfg"
    src=0
    sout="$(st_run --verify --data-home "$rdh")" || src=$?
    case "$sout" in
      *"FAIL: config lanExpiresAt is present while LAN sharing is off"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
  done
  cat > "$rcfg" <<EOF
{
  "listen": "127.0.0.1:3320",
  "dataHome": "$rdh",
  "lanSharing":
true,
  "lanListen": "192.168.1.50:3443",
  "lanTlsCert": "$rdh/lan.crt",
  "lanTlsKey": "$rdh/lan.key",
  "lanExpiresAt": 4102444800,
  "lanRevokedAt":
18446744073709551615
}
EOF
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --verify --data-home "$rdh")" || src=$?
  case "$sout" in
    *"REVOKED (lanRevokedAt=18446744073709551615)"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  case "$sout" in
    *"FAIL: config lanRevokedAt is malformed"*) stf=$((stf + 1)) ;;
  esac
  st_nopy="$st_root/no-python-bin"
  mkdir -m 700 "$st_nopy"
  st_nopy_ok=1
  for st_tool in bash cat chmod cmp cp date dirname grep head id ln ls mkdir mktemp mv rm sed sh sleep stat tail tr uname wc; do
    st_tool_path="$(command -v "$st_tool" || true)"
    if [ -z "$st_tool_path" ] || ! ln -s "$st_tool_path" "$st_nopy/$st_tool"; then
      st_nopy_ok=0
    fi
  done
  if [ "$st_nopy_ok" = 1 ] && [ ! -e "$st_nopy/python3" ] && [ ! -e "$st_nopy/plutil" ]; then
    printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":4102444800,"lanRevokedAt":1700000000}\n' "$rdh" "$rdh" "$rdh" > "$rcfg"
    chmod 600 "$rcfg"
    cp "$rcfg" "$rbak"
    printf '{"version":1,"baseUrl":"http://127.0.0.1:3320","holdingSlug":"local"}\n' > "$rdh/client.json"
    chmod 600 "$rdh/client.json"
    printf '{"version":1}\n' > "$rdh/databases-jobs.json"
    chmod 600 "$rdh/databases-jobs.json"
    src=0
    sout="$(env ERPX_PBK_SELFTEST=0 ERPX_DEV_WORKSPACE_KEY= HOME="$st_home" TMPDIR="$st_root" PATH="$st_stub:$st_nopy" bash "$0" --verify --data-home "$rdh" 2>&1)" || src=$?
    if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
    if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
    case "$sout" in
      *"FAIL: exact LAN verification unavailable (python3 missing on PATH); LAN state unverified"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"FAIL: client config version unverified (python3 missing on PATH"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"FAIL: jobs manifest version unverified (python3 missing on PATH"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"REVOKED (lanRevokedAt="*) stf=$((stf + 1)) ;;
      *"OK: config enables LAN sharing"*) stf=$((stf + 1)) ;;
      *"OK: client config version 1"*) stf=$((stf + 1)) ;;
      *"OK: jobs manifest version 1"*) stf=$((stf + 1)) ;;
    esac
    st_broken="$st_root/broken-python-bin"
    mkdir -m 700 "$st_broken"
    printf '#!/bin/sh\nexit 1\n' > "$st_broken/python3"
    chmod 700 "$st_broken/python3"
    src=0
    sout="$(env ERPX_PBK_SELFTEST=0 ERPX_DEV_WORKSPACE_KEY= HOME="$st_home" TMPDIR="$st_root" PATH="$st_broken:$st_stub:$st_nopy" bash "$0" --verify --data-home "$rdh" 2>&1)" || src=$?
    if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
    if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
    case "$sout" in
      *"FAIL: exact LAN verification unavailable (python3 interpreter failure); LAN state unverified"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"FAIL: client config version unverified (python3 interpreter failure"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"FAIL: jobs manifest version unverified (python3 interpreter failure"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"is not valid JSON"*) stf=$((stf + 1)) ;;
      *"has no version 1"*) stf=$((stf + 1)) ;;
    esac
  else
    stf=$((stf + 1))
  fi
  for bad in 'true' '1.5' '1.0' '-1' '18446744073709551616' '"1700000000"'; do
    printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":4102444800,"lanRevokedAt":%s}\n' "$rdh" "$rdh" "$rdh" "$bad" > "$rcfg"
    chmod 600 "$rcfg"
    cp "$rcfg" "$rbak"
    src=0
    sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
    if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
    if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
    case "$sout" in
      *"ALREADY REVOKED"*) stf=$((stf + 1)) ;;
    esac
  done
  for bad in 'true' '1.5' '-1' '18446744073709551616'; do
    printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":%s}\n' "$rdh" "$rdh" "$rdh" "$bad" > "$rcfg"
    chmod 600 "$rcfg"
    cp "$rcfg" "$rbak"
    src=0
    sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
    if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
    if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
  done
  printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":18446744073709551615}\n' "$rdh" "$rdh" "$rdh" > "$rcfg"
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"REVOKED: stamped lanRevokedAt="*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":4102444800,"lanRevokedAt":0}\n' "$rdh" "$rdh" "$rdh" > "$rcfg"
  chmod 600 "$rcfg"
  cp "$rcfg" "$rbak"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"ALREADY REVOKED: lanRevokedAt=0 "*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
  printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":4102444800,"lanRevokedAt":18446744073709551615}\n' "$rdh" "$rdh" "$rdh" > "$rcfg"
  chmod 600 "$rcfg"
  cp "$rcfg" "$rbak"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"ALREADY REVOKED: lanRevokedAt=18446744073709551615 "*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
  printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":4102444800,"lanRevokedAt":null}\n' "$rdh" "$rdh" "$rdh" > "$rcfg"
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"REVOKED: stamped lanRevokedAt="*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  if [ "$(grep -o '"lanRevokedAt"' "$rcfg" | wc -l | tr -dc '0-9')" != "1" ]; then stf=$((stf + 1)); fi
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"ALREADY REVOKED:"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":null}\n' "$rdh" "$rdh" "$rdh" > "$rcfg"
  chmod 600 "$rcfg"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"REVOKED: stamped lanRevokedAt="*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanListen":null,"lanTlsCert":null,"lanTlsKey":null,"lanExpiresAt":null,"lanRevokedAt":null}\n' "$rdh" > "$rcfg"
  chmod 600 "$rcfg"
  cp "$rcfg" "$rbak"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"nothing to revoke"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
  printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanRevokedAt":1700000000}\n' "$rdh" > "$rcfg"
  chmod 600 "$rcfg"
  cp "$rcfg" "$rbak"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
  cat > "$rcfg" <<EOF
{"listen":"127.0.0.1:3320","dataHome":"$rdh","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"lan.crt","lanTlsKey":"$rdh/lan.key","lanExpiresAt":4102444800}
EOF
  chmod 600 "$rcfg"
  cp "$rcfg" "$rbak"
  src=0
  sout="$(st_run --revoke-lan --data-home "$rdh")" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  if ! cmp -s "$rbak" "$rcfg"; then stf=$((stf + 1)); fi
  sreal="$st_root/real-home"
  mkdir -m 700 "$sreal"
  scfg="$sreal/private.json"
  cat > "$scfg" <<EOF
{"listen":"127.0.0.1:3320","dataHome":"$st_root/link-home","lanSharing":true,"lanListen":"192.168.1.50:3443","lanTlsCert":"$sreal/lan.crt","lanTlsKey":"$sreal/lan.key","lanExpiresAt":4102444800}
EOF
  chmod 600 "$scfg"
  ln -s "$sreal" "$st_root/link-home"
  cp "$scfg" "$rbak"
  src=0
  sout="$(st_run --revoke-lan --data-home "$st_root/link-home")" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  if ! cmp -s "$rbak" "$scfg"; then stf=$((stf + 1)); fi
  wdh="$st_root/web-home"
  mkdir -m 700 "$wdh" "$wdh/web-bundle"
  st_web_done=""
  st_web_skip=""
  printf 'x\n' > "$wdh/web-bundle/index.html"
  src=0
  sout="$(st_run --dry-run --data-home "$wdh")" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"would adopt pre-placed web bundle $wdh/web-bundle as webBundleDir"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  case "$sout" in
    *"config webBundleDir=$wdh/web-bundle"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  if [ -e "$wdh/private.json" ]; then stf=$((stf + 1)); fi
  rm -rf "$wdh/web-bundle"
  mkdir -m 700 "$st_root/web-real"
  ln -s "$st_root/web-real" "$wdh/web-bundle"
  src=0
  sout="$(st_run --dry-run --data-home "$wdh")" || src=$?
  case "$sout" in
    *"would fail, pre-placed web bundle is not a non-symlink directory owned by uid"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  case "$sout" in
    *"would adopt pre-placed web bundle"*) stf=$((stf + 1)) ;;
  esac
  rm "$wdh/web-bundle"
  mkdir -m 700 "$wdh/web-bundle"
  st_realstat="$(command -v stat || true)"
  st_web_done=" 11 12"
  if [ "$U_ID" != 0 ] && [ -n "$st_realstat" ]; then
    st_web_done="$st_web_done 13"
    st_stub2="$st_root/stub2"
    mkdir -m 700 "$st_stub2"
    cat > "$st_stub2/stat" <<EOF
#!/bin/sh
for a in "\$@"; do case "\$a" in *web-bundle*) printf '0:0\n'; exit 0;; esac; done
exec "$st_realstat" "\$@"
EOF
    chmod 700 "$st_stub2/stat"
    src=0
    sout="$(env ERPX_PBK_SELFTEST=0 ERPX_DEV_WORKSPACE_KEY= HOME="$st_home" TMPDIR="$st_root" PATH="$st_stub2:$st_stub:$PATH" bash "$0" --dry-run --data-home "$wdh" 2>&1)" || src=$?
    case "$sout" in
      *"would fail, pre-placed web bundle is not a non-symlink directory owned by uid"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"would adopt pre-placed web bundle"*) stf=$((stf + 1)) ;;
    esac
  else
    st_web_skip="$st_web_skip 13"
  fi
  chmod 777 "$wdh/web-bundle"
  src=0
  sout="$(st_run --dry-run --data-home "$wdh")" || src=$?
  case "$sout" in
    *"would fail, pre-placed web bundle is not a non-symlink directory owned by uid"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  case "$sout" in
    *"would adopt pre-placed web bundle"*) stf=$((stf + 1)) ;;
  esac
  chmod 700 "$wdh/web-bundle"
  st_web_done="$st_web_done 14"
  if [ -d "$st_root/stub2" ]; then
    st_web_done="$st_web_done 15 16"
    vdh="$st_root/web-verify"
    mkdir -m 700 "$vdh" "$vdh/web-bundle"
    cat > "$vdh/private.json" <<EOF
{"listen":"127.0.0.1:3320","dataHome":"$vdh","webBundleDir":"$vdh/web-bundle"}
EOF
    chmod 600 "$vdh/private.json"
    src=0
    sout="$(env ERPX_PBK_SELFTEST=0 ERPX_DEV_WORKSPACE_KEY= HOME="$st_home" TMPDIR="$st_root" PATH="$st_stub2:$st_stub:$PATH" bash "$0" --verify --data-home "$vdh" 2>&1)" || src=$?
    if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
    case "$sout" in
      *"FAIL: pre-placed web bundle is not a non-symlink directory owned by uid"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"FAIL: config webBundleDir is not an existing non-symlink directory"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    src=0
    sout="$(env ERPX_PBK_SELFTEST=0 ERPX_DEV_WORKSPACE_KEY= HOME="$st_home" TMPDIR="$st_root" PATH="$st_stub2:$st_stub:$PATH" bash "$0" --dry-run --data-home "$wdh" --web-bundle-dir "$wdh/web-bundle" 2>&1)" || src=$?
    case "$sout" in
      *"would fail"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"planned web bundle check would fail"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
  else
    st_web_skip="$st_web_skip 15 16"
  fi
  if [ "$U_ID" != 0 ] && [ -n "$st_realstat" ]; then
    st_web_done="$st_web_done 17"
    st_stub3="$st_root/stub3"
    mkdir -m 700 "$st_stub3" "$st_root/exttrusted"
    cat > "$st_stub3/stat" <<EOF
#!/bin/sh
for a in "\$@"; do case "\$a" in *exttrusted*) for b in "\$@"; do case "\$b" in *%u*) printf '0:0\n'; exit 0 ;; esac; done ;; esac; done
exec "$st_realstat" "\$@"
EOF
    chmod 700 "$st_stub3/stat"
    src=0
    sout="$(env ERPX_PBK_SELFTEST=0 ERPX_DEV_WORKSPACE_KEY= HOME="$st_home" TMPDIR="$st_root" PATH="$st_stub3:$st_stub:$PATH" bash "$0" --dry-run --data-home "$wdh" --web-bundle-dir "$st_root/exttrusted" 2>&1)" || src=$?
    case "$sout" in
      *"config webBundleDir=$st_root/exttrusted"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"planned web bundle check would fail"*) stf=$((stf + 1)) ;;
    esac
  else
    st_web_skip="$st_web_skip 17"
  fi
  st_sdh="$DH"
  DH="$wdh"
  if ! wok "$wdh/web-bundle"; then stf=$((stf + 1)); fi
  chmod 777 "$wdh/web-bundle"
  if wok "$wdh/web-bundle"; then stf=$((stf + 1)); fi
  chmod 700 "$wdh/web-bundle"
  chmod 770 "$wdh/web-bundle"
  if wok "$wdh/web-bundle"; then stf=$((stf + 1)); fi
  chmod 750 "$wdh/web-bundle"
  if ! wok "$wdh/web-bundle"; then stf=$((stf + 1)); fi
  chmod 700 "$wdh/web-bundle"
  st_web_done="$st_web_done 18 19 20 21"
  chmod 770 "$wdh/web-bundle"
  src=0
  sout="$(st_run --dry-run --data-home "$wdh")" || src=$?
  case "$sout" in
    *"would fail, pre-placed web bundle is not a non-symlink directory owned by uid"*"not writable by group or others"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  chmod 700 "$wdh/web-bundle"
  st_web_done="$st_web_done 22"
  case "$st_root" in
    /private/tmp/*) st_alias_root="/tmp${st_root#/private/tmp}" ;;
    /tmp/*) st_alias_root="$st_root" ;;
    *) st_alias_root="" ;;
  esac
  if [ "$U_ID" != 0 ] && [ -n "$st_realstat" ]; then
    st_web_done="$st_web_done 23 24 25 27 28"
    mkdir -m 700 "$st_root/alias-home"
    ln -s "$wdh" "$st_root/dhlink"
    stat() {
      local st_sa="$*"
      case "$st_sa" in
        *%u*web-bundle*|*web-bundle*%u*) printf '0:0\n'; return 0 ;;
      esac
      "$st_realstat" "$@"
    }
    if wok "$wdh/../web-home/web-bundle"; then stf=$((stf + 1)); fi
    if wok "$st_root/alias-home/../web-home/web-bundle"; then stf=$((stf + 1)); fi
    if wok "$st_root/dhlink/web-bundle"; then stf=$((stf + 1)); fi
    if [ -n "$st_alias_root" ]; then st_web_done="$st_web_done 26"; else st_web_skip="$st_web_skip 26"; fi
    if [ -n "$st_alias_root" ] && wok "$st_alias_root/web-home/web-bundle"; then stf=$((stf + 1)); fi
    unset -f stat
    if ! wok "$st_root/alias-home/../web-home/web-bundle"; then stf=$((stf + 1)); fi
    if ! wok "$st_root/dhlink/web-bundle"; then stf=$((stf + 1)); fi
    if [ -n "$st_alias_root" ]; then
      st_web_done="$st_web_done 29 30"
      if ! wok "$st_alias_root/web-home/web-bundle"; then stf=$((stf + 1)); fi
      DH="$st_alias_root/web-home"
      if ! wok "$wdh/web-bundle"; then stf=$((stf + 1)); fi
      DH="$wdh"
    else
      st_web_skip="$st_web_skip 29 30"
    fi
  else
    st_web_skip="$st_web_skip 23 24 25 26 27 28 29 30"
  fi
  if [ "$U_ID" != 0 ] && [ -n "$st_realstat" ]; then
    st_web_done="$st_web_done 31 32"
    mkdir -m 700 "$st_root/escape-outside" "$st_root/escape-outside/web-bundle"
    ln -s "$st_root/escape-outside" "$wdh/escape"
    if ! wok "$wdh/escape/web-bundle"; then stf=$((stf + 1)); fi
    stat() {
      local st_sa="$*"
      case "$st_sa" in
        *%u*escape*|*escape*%u*) printf '0:0\n'; return 0 ;;
      esac
      "$st_realstat" "$@"
    }
    if wok "$wdh/escape/web-bundle"; then stf=$((stf + 1)); fi
    unset -f stat
  else
    st_web_skip="$st_web_skip 31 32"
  fi
  if [ -d "$st_root/stub2" ] && [ -L "$st_root/dhlink" ]; then
    st_web_done="$st_web_done 33"
    src=0
    sout="$(env ERPX_PBK_SELFTEST=0 ERPX_DEV_WORKSPACE_KEY= HOME="$st_home" TMPDIR="$st_root" PATH="$st_stub2:$st_stub:$PATH" bash "$0" --dry-run --data-home "$wdh" --web-bundle-dir "$st_root/dhlink/web-bundle" 2>&1)" || src=$?
    case "$sout" in
      *"planned web bundle check would fail"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
  else
    st_web_skip="$st_web_skip 33"
  fi
  if [ "$U_ID" != 0 ] && [ -n "$st_realstat" ] && [ -L "$st_root/dhlink" ]; then
    st_web_done="$st_web_done 34 35"
    st_stub4="$st_root/stub4"
    mkdir -m 700 "$st_stub4"
    cat > "$st_stub4/stat" <<EOF
#!/bin/sh
for a in "\$@"; do case "\$a" in *%u*) for b in "\$@"; do case "\$b" in *dhlink*) printf '0:0\n'; exit 0 ;; esac; done ;; esac; done
exec "$st_realstat" "\$@"
EOF
    chmod 700 "$st_stub4/stat"
    src=0
    sout="$(env ERPX_PBK_SELFTEST=0 ERPX_DEV_WORKSPACE_KEY= HOME="$st_home" TMPDIR="$st_root" PATH="$st_stub4:$st_stub:$PATH" bash "$0" --dry-run --data-home "$wdh" --web-bundle-dir "$st_root/dhlink/web-bundle" 2>&1)" || src=$?
    case "$sout" in
      *"planned web bundle check would fail"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    src=0
    sout="$(st_run --dry-run --data-home "$wdh" --web-bundle-dir "$st_root/dhlink/web-bundle")" || src=$?
    case "$sout" in
      *"config webBundleDir=$st_root/dhlink/web-bundle"*) ;;
      *) stf=$((stf + 1)) ;;
    esac
    case "$sout" in
      *"planned web bundle check would fail"*) stf=$((stf + 1)) ;;
    esac
  else
    st_web_skip="$st_web_skip 34 35"
  fi
  st_wid_a="$(wid "$wdh/web-bundle")"
  rm -rf "$wdh/web-bundle"
  mkdir -m 700 "$wdh/web-bundle"
  st_wid_b="$(wid "$wdh/web-bundle")"
  if [ -z "$st_wid_a" ] || [ "$st_wid_a" = "$st_wid_b" ]; then stf=$((stf + 1)); fi
  mkdir -m 700 "$st_root/wtarget"
  ln -s "$st_root/wtarget" "$st_root/linkbundle"
  if wok "$st_root/linkbundle"; then stf=$((stf + 1)); fi
  st_web_done="$st_web_done 36 37"
  DH="$st_sdh"
  ts_hex=""
  ts_n=0
  while [ "$ts_n" -lt 64 ]; do
    ts_hex="${ts_hex}a"
    ts_n=$((ts_n + 1))
  done
  ts_stub_key="nodekey:$ts_hex"
  printf '#!/bin/sh\nif [ "$1" = ip ]; then echo 100.64.0.1; exit 0; fi\nexit 1\n' > "$st_stub/tailscale"
  chmod 700 "$st_stub/tailscale"
  export ERPX_TAILSCALE_PATH="$st_stub/tailscale"
  src=0
  sout="$(st_run --dry-run --data-home "$st_root/ts-plain" --lan-listen 100.64.0.1:3443)" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"must be a private IPv4 address"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  src=0
  sout="$(st_run --dry-run --data-home "$st_root/ts-rfc" --lan-tailscale --lan-listen 192.168.1.50:3443 --lan-tailscale-peer-nodekey "$ts_stub_key")" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"requires a Tailscale IPv4 address"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  src=0
  sout="$(st_run --dry-run --data-home "$st_root/ts-nokey" --lan-tailscale --lan-listen 100.64.0.1:3443)" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"requires --lan-tailscale-peer-nodekey"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  src=0
  sout="$(st_run --dry-run --data-home "$st_root/ts-nolan" --lan-tailscale --lan-tailscale-peer-nodekey "$ts_stub_key")" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"requires --lan-listen"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  src=0
  sout="$(st_run --dry-run --data-home "$st_root/ts-keyonly" --lan-listen 192.168.1.50:3443 --lan-tailscale-peer-nodekey "$ts_stub_key")" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"requires --lan-tailscale"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  src=0
  sout="$(st_run --dry-run --data-home "$st_root/ts-badkey" --lan-tailscale --lan-listen 100.64.0.1:3443 --lan-tailscale-peer-nodekey nodekey:XYZ)" || src=$?
  if [ "$src" = 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"must be nodekey:"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  src=0
  sout="$(st_run --dry-run --data-home "$st_root/ts-ok" --lan-tailscale --lan-listen 100.64.0.1:3443 --lan-tailscale-peer-nodekey "$ts_stub_key")" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"lanTailscaleEnabled=true"*"lanTailscalePeerNodeKey=$ts_stub_key"*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  case "$sout" in
    *"WARN could not verify"*) stf=$((stf + 1)) ;;
  esac
  src=0
  sout="$(st_run --dry-run --data-home "$st_root/ts-disabled" --lan-listen 192.168.1.50:3443)" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *lanTailscale*) stf=$((stf + 1)) ;;
  esac
  ts_home="$st_root/ts-home"
  mkdir -m 700 "$ts_home"
  printf '{"listen":"127.0.0.1:3320","dataHome":"%s","lanSharing":true,"lanListen":"100.64.0.1:3443","lanTlsCert":"%s/lan.crt","lanTlsKey":"%s/lan.key","lanExpiresAt":4102444800,"lanTailscaleEnabled":true,"lanTailscalePeerNodeKey":"%s"}\n' "$ts_home" "$ts_home" "$ts_home" "$ts_stub_key" > "$ts_home/private.json"
  chmod 600 "$ts_home/private.json"
  src=0
  sout="$(st_run --revoke-lan --dry-run --data-home "$ts_home")" || src=$?
  if [ "$src" != 0 ]; then stf=$((stf + 1)); fi
  case "$sout" in
    *"would stamp lanRevokedAt="*) ;;
    *) stf=$((stf + 1)) ;;
  esac
  if [ "$stf" != 0 ]; then
    printf 'SELFTEST: install-local-api plist-rollback FAIL (%s checks)\n' "$stf" >&2
    exit 1
  fi
  printf 'SELFTEST: install-local-api plist-rollback PASS (cases 1-4)\n'
  printf 'SELFTEST: install-local-api lan-revoke PASS (cases 5-10)\n'
  printf 'SELFTEST: install-local-api web-bundle PASS (cases executed:%s; skipped:%s)\n' "$st_web_done" "${st_web_skip:- none}"
  if [ -n "${st_upg_skip:-}" ]; then
    printf 'SELFTEST: install-local-api upgrade-rollback SKIP (cases executed:%s; skipped:%s)\n' "${st_upg_done:- none}" "$st_upg_skip"
  else
    printf 'SELFTEST: install-local-api upgrade-rollback PASS (cases executed:%s)\n' "${st_upg_done:-}"
  fi
  printf 'SELFTEST: install-local-api tailscale PASS (cases 38-46)\n'
  exit 0
fi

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
    --lan-tailscale) dup "$1"; LAN_TS=1; shift ;;
    --lan-tailscale-peer-nodekey) dup "$1"; val "$1" "${2:-}"; LAN_TS_KEY="$2"; shift 2 ;;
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
    --revoke-lan) dup "$1"; REV=1; shift ;;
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
if [ "$REV" = 1 ] && [ "$LOAD" = 1 ]; then
  die "--revoke-lan cannot be combined with --load (revoke never touches launchd)"
fi
if [ "$REV" = 1 ] && [ "$VER" = 1 ]; then
  die "--revoke-lan cannot be combined with --verify (pick --verify to inspect, or --revoke-lan to stamp lanRevokedAt)"
fi
if [ "$REV" = 1 ]; then
  [ -z "$LAN" ] || die "--revoke-lan cannot be combined with --lan-listen (revoke only stamps an existing LAN config)"
  [ -z "$LAN_DAYS" ] || die "--revoke-lan cannot be combined with --lan-days (revoke only stamps an existing LAN config)"
  [ "$LAN_TS" = 0 ] || die "--revoke-lan cannot be combined with --lan-tailscale (revoke only stamps an existing LAN config)"
  [ -z "$LAN_TS_KEY" ] || die "--revoke-lan cannot be combined with --lan-tailscale-peer-nodekey (revoke only stamps an existing LAN config)"
  [ -z "$DBPORT_RAW" ] || die "--revoke-lan cannot be combined with --database-port (revoke changes no listener or database setting)"
  [ -z "$WEB" ] || die "--revoke-lan cannot be combined with --web-bundle-dir (revoke only stamps lanRevokedAt)"
  [ -z "$EXTRA_ENV" ] || die "--revoke-lan cannot be combined with --scanner-env/--preview-env (revoke changes no plist environment)"
  [ "$READS" = 0 ] || die "--revoke-lan cannot be combined with --read-databases (revoke only stamps lanRevokedAt)"
  case " $SEEN " in *" --listen "*) die "--revoke-lan cannot be combined with --listen (revoke changes no listener)" ;; esac
  case " $SEEN " in *" --binary "*) die "--revoke-lan cannot be combined with --binary (revoke never touches launchd)" ;; esac
  case " $SEEN " in *" --label "*) die "--revoke-lan cannot be combined with --label (revoke never touches launchd)" ;; esac
  case " $SEEN " in *" --plist-dir "*) die "--revoke-lan cannot be combined with --plist-dir (revoke never touches launchd)" ;; esac
  case " $SEEN " in *" --jobs-roles "*) die "--revoke-lan cannot be combined with --jobs-roles (revoke only stamps lanRevokedAt)" ;; esac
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
  if [ "$LAN_TS" = 1 ]; then
    if ! ts_ip_ok "$LAN_IP"; then
      die "--lan-tailscale requires a Tailscale IPv4 address (100.64/10) in --lan-listen: $LAN"
    fi
  else
    case "$LAN_IP" in
      10.*) ;;
      192.168.*) ;;
      172.1[6-9].*|172.2[0-9].*|172.3[0-1].*) ;;
      *) die "--lan-listen must be a private IPv4 address (10/8, 172.16/12, 192.168/16): $LAN" ;;
    esac
  fi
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

if [ "$LAN_TS" = 1 ] || [ -n "$LAN_TS_KEY" ]; then
  [ -n "$LAN" ] || die "--lan-tailscale requires --lan-listen"
  [ -n "$LAN_TS_KEY" ] || die "--lan-tailscale requires --lan-tailscale-peer-nodekey (confirm the peer device identity first: tailscale whois --json <peer Tailscale IP>)"
  [ "$LAN_TS" = 1 ] || die "--lan-tailscale-peer-nodekey requires --lan-tailscale"
  ts_key_ok "$LAN_TS_KEY" || die "--lan-tailscale-peer-nodekey must be nodekey:<64 lowercase hex>: $LAN_TS_KEY"
fi

if [ "$LAN_TS" = 1 ] && [ "$VER" != 1 ]; then
  if ! ts_verified; then
    if [ "$DRY" = 1 ]; then
      printf 'DRY-RUN: WARN could not verify %s as a local Tailscale address (tailscale ip -4); a real install requires this check to pass\n' "$LAN_IP"
    else
      die "--lan-listen $LAN is not a verified local Tailscale address (tailscale ip -4 did not list $LAN_IP); refusing Tailscale LAN"
    fi
  fi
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
WEB_ID=""
if [ -e "$DH/web-bundle" ] || [ -L "$DH/web-bundle" ]; then
  if wok "$DH/web-bundle"; then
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
cfg_ts="false"
cfg_ts_key=""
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
  cfg_ts_key="$(sed -n 's/.*"lanTailscalePeerNodeKey": *"\([^"]*\)".*/\1/p' "$CFG" 2>/dev/null | head -n 1)"
  if grep -q '"lanTailscaleEnabled": *true' "$CFG" 2>/dev/null; then
    cfg_ts="true"
  fi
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
    if [ "$LAN_TS" = 1 ] && { [ "$cfg_ts" != "true" ] || [ "$cfg_ts_key" != "$LAN_TS_KEY" ]; }; then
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
  py_state="missing"
  if command -v python3 >/dev/null 2>&1; then
    if python3 -c pass >/dev/null 2>&1; then
      py_state="ok"
    else
      py_state="broken"
    fi
  fi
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
      if wok "$cfg_web"; then
        vok "config webBundleDir is an existing non-symlink directory not writable by group or others: $cfg_web"
      else
        vbad "config webBundleDir is not an existing non-symlink directory trusted by the installer checks (owned by uid $U_ID under the data home, not writable by group or others): $cfg_web"
      fi
    fi
    lan_py=""
    lan_on=0
    lan_parse=0
    rev_st="absent"
    rev_val=""
    exp_st="absent"
    ts_st="absent"
    if [ "$py_state" = "ok" ]; then
      lan_py="$(python3 -c 'import json,sys
def _hook(pairs):
    d={}
    for k,v in pairs:
        if k in d: raise ValueError(k)
        d[k]=v
    return d
def _st(k):
    if k not in d: return "absent"
    v=d[k]
    if v is None: return "none"
    if type(v) is int and 0<=v<=18446744073709551615: return "value:"+str(v)
    return "bad"
def _ts():
    if "lanTailscaleEnabled" not in d and "lanTailscalePeerNodeKey" not in d: return "absent"
    en=d.get("lanTailscaleEnabled")
    kn=d.get("lanTailscalePeerNodeKey")
    if en is None and kn is None: return "none"
    if en is False and kn is None: return "none"
    if en is not True: return "bad"
    if type(kn) is not str: return "bad"
    import re
    if re.fullmatch(r"nodekey:[0-9a-f]{64}",kn) is None: return "bad"
    ll=d.get("lanListen")
    if type(ll) is not str: return "bad"
    try:
        parts=[int(x) for x in ll.rsplit(":",1)[0].split(".")]
    except Exception:
        return "bad"
    if len(parts)!=4 or parts[0]!=100 or not (64<=parts[1]<=127): return "bad"
    return "on"
try:
    d=json.load(open(sys.argv[1],encoding="utf-8"),object_pairs_hook=_hook)
except Exception:
    sys.exit(1)
if type(d) is not dict: sys.exit(1)
print("on" if d.get("lanSharing") is True else "off",_st("lanRevokedAt"),_st("lanExpiresAt"),_ts())' "$CFG" 2>/dev/null || true)"
      if [ -n "$lan_py" ]; then
        lan_parse=1
        case "$lan_py" in
          'on '*) lan_on=1 ;;
        esac
        lan_rest="${lan_py#* }"
        rev_tok="${lan_rest%% *}"
        exp_tok="${lan_rest#* }"
        case "$rev_tok" in
          value:*) rev_st="value"; rev_val="${rev_tok#value:}" ;;
          *) rev_st="$rev_tok" ;;
        esac
        exp_first="${exp_tok%% *}"
        case "$exp_first" in
          value:*) exp_st="value" ;;
          *) exp_st="$exp_first" ;;
        esac
        ts_tok="${exp_tok#* }"
        ts_tok="${ts_tok%% *}"
        case "$ts_tok" in
          on) ts_st="on" ;;
          *) ts_st="$ts_tok" ;;
        esac
      else
        rev_st="bad"
        exp_st="bad"
      fi
    fi
    if [ "$lan_parse" = 0 ]; then
      if [ "$py_state" = "ok" ]; then
        vbad "config is not valid JSON (exact parse failed): $CFG"
      elif [ "$py_state" = "broken" ]; then
        vbad "exact LAN verification unavailable (python3 interpreter failure); LAN state unverified: $CFG"
      else
        vbad "exact LAN verification unavailable (python3 missing on PATH); LAN state unverified: $CFG"
      fi
    elif [ "$lan_on" = 1 ]; then
      if [ "$rev_st" = "value" ]; then
        vwarn "config LAN sharing is REVOKED (lanRevokedAt=${rev_val:-unknown}); server denies LAN startup and requests regardless of expiry"
      elif [ "$rev_st" = "bad" ]; then
        vbad "config lanRevokedAt is malformed (expected unsigned Unix seconds); server rejects this config"
      else
        vok "config enables LAN sharing"
      fi
      if [ "$exp_st" = "bad" ]; then
        vbad "config lanExpiresAt is malformed (expected unsigned Unix seconds); server rejects this config"
      fi
      if [ "$ts_st" = "bad" ]; then
        vbad "config Tailscale LAN fields are malformed or incomplete (lanTailscaleEnabled/lanTailscalePeerNodeKey/lanListen); server rejects this config"
      elif [ "$ts_st" = "on" ]; then
        vok "config enables Tailscale LAN for one confirmed peer"
      fi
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
      if [ "$rev_st" != "absent" ] && [ "$rev_st" != "none" ]; then
        vbad "config lanRevokedAt is present while LAN sharing is off; server rejects this config"
      fi
      if [ "$exp_st" != "absent" ] && [ "$exp_st" != "none" ]; then
        vbad "config lanExpiresAt is present while LAN sharing is off; server rejects this config"
      fi
      if [ "$ts_st" != "absent" ] && [ "$ts_st" != "none" ]; then
        vbad "config Tailscale LAN fields are present while LAN sharing is off; server rejects this config"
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
    if [ "$py_state" = "ok" ]; then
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
    fi
    if [ "$cli_ver" = 1 ]; then
      vok "client config version 1"
    elif [ "$py_state" = "broken" ]; then
      vbad "client config version unverified (python3 interpreter failure; exact JSON parsing unavailable): $CLI"
    elif [ "$py_state" = "missing" ]; then
      vbad "client config version unverified (python3 missing on PATH; exact JSON parsing unavailable): $CLI"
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
    if wok "$DH/web-bundle"; then
      vok "pre-placed web bundle is a non-symlink directory owned by uid $U_ID and not writable by group or others: $DH/web-bundle"
      if [ "$web_orphan" = 1 ]; then
        vwarn "pre-placed web bundle $DH/web-bundle is not referenced by config webBundleDir; the installer preserves config unchanged (serve it needs a new data home or a manual config edit)"
      fi
    else
      vbad "pre-placed web bundle is not a non-symlink directory owned by uid $U_ID and not writable by group or others: $DH/web-bundle; the installer would refuse it"
    fi
  fi
  if [ -n "$WEB" ] && [ "$have_cfg" = 0 ] && [ "$web_adopted" = 0 ]; then
    if wok "$WEB"; then
      vok "requested web bundle is an existing non-symlink directory not writable by group or others: $WEB"
    else
      vbad "requested web bundle is not an existing non-symlink directory trusted by the installer checks (owned by uid $U_ID under the data home, not writable by group or others): $WEB"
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
      if [ "$py_state" = "ok" ]; then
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
      fi
      if [ "$jm_ver" = 1 ]; then
        vok "jobs manifest version 1"
      elif [ "$py_state" = "broken" ]; then
        vbad "jobs manifest version unverified (python3 interpreter failure; exact JSON parsing unavailable): $JMAN"
      elif [ "$py_state" = "missing" ]; then
        vbad "jobs manifest version unverified (python3 missing on PATH; exact JSON parsing unavailable): $JMAN"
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

if [ "$REV" = 1 ]; then
  command -v python3 >/dev/null 2>&1 || die "--revoke-lan needs python3 on PATH to validate $CFG without printing its secrets; refusing"
  [ -d "$DH" ] || die "--revoke-lan needs an existing data home: $DH"
  if [ "$dh_link" = 1 ] || [ -L "$DH" ]; then
    die "data home is a symlink; refusing to revoke LAN through it: $DH"
  fi
  rcur=""
  rrest="${DH#/}"
  while [ -n "$rrest" ]; do
    case "$rrest" in
      */*) rcomp="${rrest%%/*}"; rrest="${rrest#*/}" ;;
      *) rcomp="$rrest"; rrest="" ;;
    esac
    rcur="$rcur/$rcomp"
    if [ -L "$rcur" ]; then
      case "$rcur" in
        /var|/tmp|/etc)
          rtgt="$(CDPATH= cd -- "$rcur" 2>/dev/null && pwd -P || true)"
          case "$rcur:$rtgt" in
            /var:/private/var|/tmp:/private/tmp|/etc:/private/etc) ;;
            *) die "data home path component $rcur is a symlink to ${rtgt:-an unknown target}; refusing to revoke LAN through it: $DH" ;;
          esac ;;
        *) die "data home path component $rcur is a symlink; refusing to revoke LAN through it: $DH" ;;
      esac
    fi
  done
  [ -f "$CFG" ] && [ ! -L "$CFG" ] || die "no existing owned config to revoke LAN in: $CFG (run the installer first)"
  cm="$(modep "$CFG")"
  [ "$cm" = "600" ] || die "config mode is ${cm:-unknown}, expected 0600; refusing to modify $CFG"
  co="$(ownp "$CFG")"
  case "$co" in
    "$U_ID":*) ;;
    *) die "config $CFG is owned by ${co:-unknown}, expected uid $U_ID; refusing to modify it" ;;
  esac
  rpy='import json,sys,re
def hook(pairs):
    d={}
    for k,v in pairs:
        if k in d: raise ValueError(k)
        d[k]=v
    return d
def load(p):
    f=open(p,encoding="utf-8",newline="")
    raw=f.read()
    f.close()
    return raw,json.loads(raw,object_pairs_hook=hook)
def u64(v):
    return type(v) is int and 0<=v<=18446744073709551615
def lan_ok(doc):
    for k in ["lanListen","lanTlsCert","lanTlsKey"]:
        v=doc.get(k)
        if type(v) is not str or v.strip()=="": return False
    def norm(p):
        return "/"+"/".join(c for c in p.split("/") if c not in ("","."))
    cert=doc["lanTlsCert"]; key=doc["lanTlsKey"]
    if not cert.startswith("/") or not key.startswith("/"): return False
    if norm(cert)==norm(key): return False
    for v in [cert,key]:
        if any(ord(c)<32 or ord(c)==127 for c in v): return False
    if "lanExpiresAt" in doc and doc["lanExpiresAt"] is not None:
        v=doc["lanExpiresAt"]
        if not u64(v): return False
    en=doc.get("lanTailscaleEnabled")
    if en is not None and en is not True and en is not False: return False
    if en is True:
        kn=doc.get("lanTailscalePeerNodeKey")
        if type(kn) is not str or re.fullmatch(r"nodekey:[0-9a-f]{64}",kn) is None: return False
        ll=doc.get("lanListen")
        if type(ll) is not str: return False
        try:
            parts=[int(x) for x in ll.rsplit(":",1)[0].split(".")]
        except Exception:
            return False
        if len(parts)!=4 or parts[0]!=100 or not (64<=parts[1]<=127): return False
    elif doc.get("lanTailscalePeerNodeKey") is not None:
        return False
    return True
mode=sys.argv[1]
path=sys.argv[2]
if mode=="check":
    exp_home=sys.argv[3]
    try:
        raw,doc=load(path)
    except Exception:
        sys.exit(1)
    if type(doc) is not dict: sys.exit(1)
    if doc.get("dataHome")!=exp_home: sys.exit(1)
    if doc.get("lanSharing") is not True:
        for k in ["lanListen","lanTlsCert","lanTlsKey","lanExpiresAt","lanRevokedAt","lanTailscaleEnabled","lanTailscalePeerNodeKey"]:
            if doc.get(k) is not None: sys.exit(1)
        print("off")
        sys.exit(0)
    if not lan_ok(doc): sys.exit(1)
    v=doc.get("lanRevokedAt")
    if v is None:
        print("absent")
        sys.exit(0)
    if u64(v):
        print("revoked "+str(v))
        sys.exit(0)
    sys.exit(1)
now=sys.argv[3]
out=sys.argv[4]
exp_home=sys.argv[5]
try:
    raw,doc=load(path)
except Exception:
    sys.exit(1)
if type(doc) is not dict: sys.exit(1)
if doc.get("dataHome")!=exp_home: sys.exit(1)
if doc.get("lanSharing") is not True: sys.exit(1)
if doc.get("lanRevokedAt") is not None: sys.exit(1)
if not lan_ok(doc): sys.exit(1)
text=None
if "lanRevokedAt" in doc:
    m=re.search("\"lanRevokedAt\"[ \t\r\n]*:[ \t\r\n]*null(?=[ \t\r\n]*[,}])",raw)
    if m is None: sys.exit(1)
    text=raw[:m.end()-4]+now+raw[m.end():]
else:
    anchor=None
    for key in ["lanExpiresAt","lanTlsKey","lanListen","lanSharing"]:
        m=re.search("\""+key+"\"[ \t\r\n]*:[ \t\r\n]*",raw)
        if m is not None:
            anchor=m
            break
    if anchor is None: sys.exit(1)
    i=anchor.end()
    if i>=len(raw): sys.exit(1)
    c=raw[i]
    end=None
    if c=="\"":
        j=i+1
        while j<len(raw):
            if raw[j]=="\\": j+=2
            elif raw[j]=="\"": break
            else: j+=1
        if j>=len(raw): sys.exit(1)
        end=j+1
    elif c.isdigit() or c=="-":
        j=i
        while j<len(raw) and (raw[j].isdigit() or raw[j] in ".-+eE"): j+=1
        end=j
    elif c.isalpha():
        j=i
        while j<len(raw) and raw[j].isalpha(): j+=1
        end=j
    if end is None: sys.exit(1)
    field="\"lanRevokedAt\": "+now
    rest=raw[end:]
    lm=re.match("[ \t]*\r?\n",rest)
    if lm is not None:
        ls=raw.rfind("\n",0,anchor.start())+1
        indent=raw[ls:anchor.start()]
        if indent.strip(" \t")=="":
            text=raw[:end]+",\n"+indent+field+raw[end:]
    if text is None:
        text=raw[:end]+", "+field+raw[end:]
try:
    doc2=json.loads(text,object_pairs_hook=hook)
except Exception:
    sys.exit(1)
if type(doc2) is not dict: sys.exit(1)
exp=dict(doc)
exp["lanRevokedAt"]=int(now)
if doc2!=exp: sys.exit(1)
if out!="-":
    f=open(out,"w",encoding="utf-8",newline="")
    f.write(text)
    f.close()'
  rst="$(python3 -c "$rpy" check "$CFG" "$DH")" || die "config $CFG is not a valid owned Local document; refusing to stamp lanRevokedAt (fix $CFG manually)"
  case "$rst" in
    absent) ;;
    off) die "LAN sharing is not enabled in $CFG; nothing to revoke" ;;
    "revoked "*)
      printf 'ALREADY REVOKED: lanRevokedAt=%s in %s (unchanged; no launchd, database, listener or restart actions)\n' "${rst#revoked }" "$CFG"
      exit 0
      ;;
    *) die "could not validate $CFG for --revoke-lan; refusing" ;;
  esac
  rn="$(date +%s)"
  case "$rn" in
    ''|*[!0-9]*) die "could not read Unix time for lanRevokedAt" ;;
  esac
  if [ "$DRY" = 1 ]; then
    python3 -c "$rpy" stamp "$CFG" "$rn" - "$DH" >/dev/null || die "planned lanRevokedAt stamp does not validate against $CFG; refusing"
    printf 'DRY-RUN: would stamp lanRevokedAt=%s in %s atomically (mode 0600 preserved, all other fields unchanged; no launchd, database, listener or restart actions)\n' "$rn" "$CFG"
    exit 0
  fi
  rorg="$(mktemp "$DH/.private.json.revoke-orig.XXXXXX")" || die "could not create a preserved-copy path in $DH; refusing to modify $CFG"
  if ! cp -p "$CFG" "$rorg"; then
    rm -f "$rorg"
    die "could not preserve $CFG to $rorg; refusing to modify it"
  fi
  if ! chmod 600 "$rorg"; then
    rm -f "$rorg"
    die "could not secure preserved config copy $rorg to mode 0600; refusing to modify $CFG"
  fi
  if ! rtmp="$(mktemp "$DH/.private.json.revoke.XXXXXX")"; then
    die "could not create a temporary config in $DH; refusing to modify $CFG (preserved copy kept at $rorg)"
  fi
  if ! python3 -c "$rpy" stamp "$CFG" "$rn" "$rtmp" "$DH"; then
    rm -f "$rtmp" "$rorg"
    die "lanRevokedAt stamp failed validation for $CFG; original preserved unchanged (no launchd, database or listener changes)"
  fi
  if ! chmod 600 "$rtmp"; then
    rm -f "$rtmp" "$rorg"
    die "could not set mode 0600 on stamped config copy $rtmp; refusing to publish (original $CFG unchanged)"
  fi
  if [ -L "$CFG" ] || [ ! -f "$CFG" ] || ! cmp -s "$rorg" "$CFG" || [ "$(modep "$CFG")" != "600" ]; then
    rm -f "$rtmp"
    die "$CFG changed during --revoke-lan; refusing to publish stamped copy (preserved pre-revoke copy kept at $rorg for manual recovery)"
  fi
  vst="$(python3 -c "$rpy" check "$rtmp" "$DH" 2>/dev/null || true)"
  if [ "$vst" != "revoked $rn" ]; then
    rm -f "$rtmp"
    die "stamped copy $rtmp does not validate as lanRevokedAt=$rn; refusing to publish (preserved pre-revoke copy kept at $rorg)"
  fi
  touch -r "$CFG" "$rtmp" 2>/dev/null || true
  if ! mv "$rtmp" "$CFG"; then
    rm -f "$rtmp"
    die "could not publish stamped config to $CFG (preserved pre-revoke copy kept at $rorg; original unchanged when publish fails)"
  fi
  rm -f "$rorg"
  printf 'REVOKED: stamped lanRevokedAt=%s in %s atomically (mode 0600 and ownership preserved, all other fields unchanged; no launchd, database, listener or restart actions taken)\n' "$rn" "$CFG"
  exit 0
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
if [ -n "$WEB" ] && ! wok "$WEB"; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned web bundle check would fail, not an existing non-symlink directory trusted by the installer checks: %s\n' "$WEB"
  else
    die "web bundle dir is not an existing non-symlink directory trusted by the installer checks (owned by uid $U_ID under the data home, not writable by group or others): $WEB (pass --web-bundle-dir PATH to an existing non-symlink directory)"
  fi
fi
if [ -n "$WEB" ]; then
  WEB_ID="$(wid "$WEB")"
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
if [ "$have_pgd" = 1 ] && [ "$pgport_eff" != "$DBPORT" ]; then
  if [ "$DRY" = 1 ]; then
    printf 'DRY-RUN: WARN planned cluster port check would fail, owned cluster at %s is configured for port %s but this install uses database port %s; refusing to reuse it\n' "$PGD" "${pgport_eff:-unknown}" "$DBPORT"
  else
    die "owned cluster at $PGD is configured for port ${pgport_eff:-unknown} but this install uses database port $DBPORT; refusing to start or reuse it (stop it with pg_ctl -D \"$PGD\" stop, fix the port in $PGD/postgresql.conf or $CFG so they agree, then re-run)"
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
    printf 'DRY-RUN: WARN planned data home check would fail, pre-placed web bundle is not a non-symlink directory owned by uid %s and not writable by group or others: %s\n' "$U_ID" "$DH/web-bundle"
  else
    die "pre-placed web bundle $DH/web-bundle is not a non-symlink directory owned by uid $U_ID and not writable by group or others; refusing (remove it, replace it with a real directory owned by you and not writable by group or others, chown it to you and remove group/other write permission, or pass --web-bundle-dir PATH)"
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
      ts_suffix=""
      if [ "$LAN_TS" = 1 ]; then
        ts_suffix=", lanTailscaleEnabled=true, lanTailscalePeerNodeKey=$LAN_TS_KEY"
      fi
      if [ -n "$EXPIRY" ]; then
        printf 'DRY-RUN: config LAN fields: lanSharing=true, lanListen=%s, lanTlsCert=%s, lanTlsKey=%s, lanExpiresAt=%s%s\n' "$LAN" "$CRT" "$KEY" "$EXPIRY" "$ts_suffix"
      else
        printf 'DRY-RUN: config LAN fields: lanSharing=true, lanListen=%s, lanTlsCert=%s, lanTlsKey=%s%s (no expiry)\n' "$LAN" "$CRT" "$KEY" "$ts_suffix"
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
      printf 'DRY-RUN: would preserve an existing owned plist %s (mktemp copy, validated before publish) and restore and reload it if bootout/bootstrap/verification fails (plist-only rollback: the server binary %s and config %s are not preserved, installed or restored by this installer; a symlinked binary is used as-is and never overwritten, and a symlink plist or plist dir is never overwritten)\n' "$PST" "$BIN" "$CFG"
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
        printf '  "lanExpiresAt": %s' "$EXPIRY"
      else
        printf '  "lanTlsKey": "%s"' "$(je "$KEY")"
      fi
      if [ "$LAN_TS" = 1 ]; then
        printf ',\n  "lanTailscaleEnabled": true,\n  "lanTailscalePeerNodeKey": "%s"\n' "$(je "$LAN_TS_KEY")"
      else
        printf '\n'
      fi
    fi
    printf '}\n'
  } > "$ctmp"
  chmod 600 "$ctmp"
  if [ -n "$WEB" ]; then
    if ! wok "$WEB" || [ -z "$WEB_ID" ] || [ "$(wid "$WEB")" != "$WEB_ID" ]; then
      rm -f "$ctmp"
      die "web bundle $WEB changed during install (symlink, ownership, mode or identity); refusing to write $CFG (re-run to revalidate)"
    fi
  fi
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
if [ -L "$PST_DIR" ]; then
  die "plist dir $PST_DIR is a symlink; refusing to preserve or publish a plist through it: $PST (pass a real --plist-dir, or replace the symlink with a directory manually)"
fi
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
PBK=""
if [ -e "$PST" ]; then
  if [ -L "$PST" ] || [ ! -f "$PST" ]; then
    rm -f "$ptmp"
    die "existing plist $PST is a symlink or not a regular file; refusing to preserve or replace it (remove or replace $PST manually, then re-run)"
  fi
  if ! PBK="$(mktemp "$PST_DIR/.$LABEL.plist.bak.XXXXXX")"; then
    rm -f "$ptmp"
    die "could not create a preserved-copy path in $PST_DIR; refusing to replace $PST"
  fi
  if ! cp -p "$PST" "$PBK"; then
    rm -f "$ptmp" "$PBK"
    die "could not preserve existing plist $PST to $PBK; refusing to replace it"
  fi
  PMODE="$(modep "$PST")"
  POWNID="$(ownp "$PST")"
  if ! chmod 600 "$PBK"; then
    rm -f "$ptmp" "$PBK"
    die "could not secure preserved plist copy $PBK to mode 0600; refusing to replace $PST"
  fi
  if ! pownf "$PBK"; then
    rm -f "$ptmp" "$PBK"
    die "preserved copy $PBK does not validate as this install's plist; refusing to replace $PST"
  fi
  printf 'PRESERVED: existing plist %s -> %s\n' "$PST" "$PBK"
fi
if [ -L "$PST_DIR" ]; then
  rm -f "$ptmp"
  die "plist dir $PST_DIR is a symlink; refusing to publish through it: $PST (preserved copy: ${PBK:-none})"
fi
if [ ! -x "$BIN" ]; then
  rm -f "$ptmp"
  die "server binary missing or not executable: $BIN; refusing to replace $PST (preserved copy: ${PBK:-none})"
fi
if [ -n "$PBK" ]; then
  if [ -L "$PST" ] || [ ! -f "$PST" ] || ! cmp -s "$PBK" "$PST"; then
    rm -f "$ptmp"
    die "existing plist $PST changed during install; refusing to replace it (preserved copy kept at $PBK for manual recovery)"
  fi
elif [ -e "$PST" ] || [ -L "$PST" ]; then
  rm -f "$ptmp"
  die "plist $PST appeared during install; refusing to overwrite it"
fi
if [ -n "$PMODE" ] && ! chmod "$PMODE" "$ptmp"; then
  rm -f "$ptmp"
  die "could not set mode $PMODE on new plist to match preserved plist $PST; refusing to publish (preserved copy: ${PBK:-none})"
fi
if [ -n "$POWNID" ] && ! chown "$POWNID" "$ptmp" 2>/dev/null; then
  warn "could not set ownership $POWNID on new plist $ptmp to match $PST; publishing with installer ownership"
fi
if [ "$LOAD" = 1 ] && agent_loaded && ! lown; then
  rm -f "$ptmp"
  die "loaded agent gui/$U_ID/$LABEL does not match this install (plist $PST, binary $BIN, data home $DH); refusing to replace $PST while it is running (preserved copy: ${PBK:-none})"
fi
mv "$ptmp" "$PST"
printf 'WROTE: %s\n' "$PST"

if [ "$LOAD" = 1 ]; then
  was_loaded=0
  if agent_loaded; then
    was_loaded=1
    if ! lown; then
      if [ -n "$PBK" ]; then
        if restorep; then
          discp
        else
          warn "could not restore preserved plist (kept at $PBK for manual recovery)"
        fi
      fi
      die "loaded agent gui/$U_ID/$LABEL does not match this install (plist $PST, binary $BIN, data home $DH); refusing to bootout it (previous plist restored when a preserved copy was available)"
    fi
    printf 'RELOADING: %s is already loaded in gui/%s; booting out so the freshly written plist takes effect\n' "$LABEL" "$U_ID"
    if ! launchctl bootout "gui/$U_ID/$LABEL"; then
      if agent_loaded; then
        restored_note="previous plist restored; the agent is still loaded from the previous plist in memory"
        if [ -n "$PBK" ]; then
          if restorep; then
            discp
          else
            restored_note="preserved previous plist kept at $PBK for manual recovery"
          fi
        fi
        die "launchctl bootout gui/$U_ID/$LABEL failed and the agent is still loaded; refusing to bootstrap over gui/$U_ID/$LABEL ($restored_note) (confirm this install owns gui/$U_ID/$LABEL, then run: launchctl bootout gui/$U_ID/$LABEL; launchctl bootstrap gui/$U_ID \"$PST\")"
      fi
      warn "launchctl bootout gui/$U_ID/$LABEL failed but the agent is no longer loaded; continuing to bootstrap"
    fi
  fi
  bootok=0
  if launchctl bootstrap "gui/$U_ID" "$PST"; then
    if lown; then
      bootok=1
    else
      warn "launchctl bootstrap of $PST did not register gui/$U_ID/$LABEL as this install (plist $PST, binary $BIN, data home $DH); treating the load as failed"
    fi
  fi
  if [ "$bootok" = 1 ]; then
    printf 'LOADED: %s via launchctl bootstrap\n' "$LABEL"
    n=0
    while [ "$n" -lt 30 ]; do
      if has_table; then
        break
      fi
      n=$((n + 1))
      sleep 1
    done
    if ! pok; then
      warn "loaded agent gui/$U_ID/$LABEL did not verify after bootstrap (expected agent loaded as this install: plist $PST, binary $BIN, --local-config $CFG, and holding_bindings table in $CTL_DB); treating the load as failed -- check $LOGD/local-api.error.log and $LOGD/local-api.log"
      rollbk
      if [ -n "$PBK" ]; then
        kpbk
      fi
      die "launchctl bootstrap gui/$U_ID \"$PST\" registered but the agent did not verify after load; refusing to report success (rollback: $rb_note)"
    fi
    src=0
    seed || src=$?
    if [ "$src" != 0 ]; then
      rollbk
      if [ -n "$PBK" ]; then
        kpbk
      fi
      die "post-load seed failed (exit $src); rollback: $rb_note -- fix the database error, then re-run the installer"
    fi
    if [ "$RC" = 1 ]; then
      n=0
      while [ "$n" -lt 30 ] && ! has_mig "$CTL_READ_DB"; do
        n=$((n + 1))
        sleep 1
      done
    fi
    if [ "$RH" = 1 ]; then
      n=0
      while [ "$n" -lt 30 ] && ! has_mig "$HLD_READ_DB"; do
        n=$((n + 1))
        sleep 1
      done
    fi
    grc=0
    grant_jobs_all || grc=$?
    if [ "$grc" != 0 ]; then
      rollbk
      if [ -n "$PBK" ]; then
        kpbk
      fi
      die "post-load jobs grant failed (exit $grc); rollback: $rb_note -- fix the database error, then re-run the installer"
    fi
    discp
  else
    rollbk
    if [ -n "$PBK" ]; then
      kpbk
    fi
    die "launchctl bootstrap gui/$U_ID \"$PST\" failed; the agent was not (re)loaded ($rb_note) (if gui/$U_ID/$LABEL is still loaded from an older plist, confirm it matches this install, then run: launchctl bootout gui/$U_ID/$LABEL; launchctl bootstrap gui/$U_ID \"$PST\")"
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

if [ -n "$PBK" ]; then
  kpbk
  if agent_loaded && lown; then
    printf '  (install only: the loaded agent still runs the previous plist in memory; the new plist at %s takes effect on next bootout+bootstrap -- see KEPT line above to roll back)\n' "$PST"
  else
    printf '  (install only: the agent was not loaded by this run as this install; the preserved previous plist is kept for manual rollback -- see KEPT line above)\n'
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
if agent_loaded && lown; then
  printf 'Stop agent:    launchctl bootout gui/%s/%s\n' "$U_ID" "$LABEL"
elif agent_loaded; then
  printf 'Stop agent:    agent gui/%s/%s is loaded but does not match this install; bootout refused (confirm ownership manually before booting it out)\n' "$U_ID" "$LABEL"
else
  printf 'Stop agent:    agent gui/%s/%s is not loaded; nothing to bootout\n' "$U_ID" "$LABEL"
fi
printf 'Stop database: pg_ctl -D "%s" stop\n' "$PGD"
