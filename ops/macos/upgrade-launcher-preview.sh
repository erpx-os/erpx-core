#!/usr/bin/env bash
set -euo pipefail

DEST=""
NEXT=""
FALLBACK=""
ROLLBACK=0
STATUS=0
DRY=0
SEEN=""
VERIFY_SCRIPT=""
PARENT=""
BASE=""
FBPATH=""
STATEPATH=""
LOCK=""
LOCK_HELD=0
STAGE=""
STAGEAPP=""
STATETMP=""
PUB_ASIDE=""
PUB_RESTORE=0
CMP=0
D_ID=""
D_EXE=""
D_VER=""
D_MIN=""
N_ID=""
N_EXE=""
N_VER=""
N_MIN=""
F_ID=""
F_EXE=""
F_VER=""
F_MIN=""
S_ID=""
S_EXE=""
S_VER=""
S_MIN=""
S_SCHEMA="none"
S_CUR=""
S_FBV=""

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }
warn() { printf 'WARN: %s\n' "$*" >&2; }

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

usage() {
  cat <<'EOF'
Usage: upgrade-launcher-preview.sh --destination PATH.app --next PATH.app [options]
       upgrade-launcher-preview.sh --rollback --destination PATH.app [options]
       upgrade-launcher-preview.sh --status --destination PATH.app [options]

Local opt-in offline preview upgrade/rollback between verified preview
bundles. Nothing is installed into system locations (/Applications and
similar are refused), nothing is signed, and bundle binaries are never
executed. The only writes are the destination/fallback bundle swap, a
schema=1 state file, a per-destination lock directory, and staging
directories next to the destination.

  --destination PATH.app  Existing preview bundle to upgrade or roll back
                          (required; must already be a verified bundle)
  --next PATH.app         Verified newer preview bundle (upgrade only)
  --fallback PATH.app     Where the previous bundle is retained (upgrade)
                          or which retained bundle to roll back to
                          (default: <destination-dir>/<name>.fallback.app;
                          must sit beside --destination)
  --rollback              Swap the retained fallback bundle back into place
  --status                Print destination/fallback versions; writes nothing
  --dry-run               Verify and print the plan; writes nothing
  -h, --help              Show this help

Both bundles are verified with the sibling verify-launcher-preview.sh
before anything changes, and the staged/published result is verified
again against the expected bundle snapshot (identifier, executable,
version, minimum OS); the previous bundle is re-verified against its
snapshot before any automatic restore. If post-publish verification
of the next bundle fails (or is interrupted), the rejected bundle is
moved aside and the previous bundle is restored to the destination
path. Identifier, executable name and LSMinimumSystemVersion must match
exactly (anything else is an unsupported schema); upgrade requires a
strictly newer version, rollback a strictly older fallback. The previous
bundle is always retained at the fallback path and is never deleted by
upgrade; an existing fallback blocks upgrade until you roll back or
remove it yourself. Symlinked paths or bundles, unsafe destinations,
overlapping paths, a corrupt state file, and a second simultaneous
upgrade/rollback of the same destination are all refused.
State file: <destination-dir>/.<name>.preview-upgrade.state (schema=1).
Lock: <destination-dir>/.<name>.preview-upgrade.lock (removed on exit;
a leftover lock from a killed run must be removed manually).
EOF
}

abspath() {
  case "$1" in
    /*) p="$1" ;;
    *) p="$(pwd)/$1" ;;
  esac
  while :; do
    case "$p" in
      */./*) p="${p%%/./*}/${p#*/./}" ;;
      */.) p="${p%/.}" ;;
      */)
        [ "$p" = "/" ] && break
        p="${p%/}"
        ;;
      *) break ;;
    esac
  done
  printf '%s' "$p"
}

chkpath() {
  case "$1" in
    *$'\n'*|*$'\r'*|*\\*|*//*) die "invalid path: $1" ;;
  esac
  p="$(abspath "$1")"
  case "$p" in
    /|/Applications|/Applications/*|/Library|/Library/*|/System|/System/*|/usr|/usr/*|/bin|/bin/*|/sbin|/sbin/*|/etc|/etc/*|/var|/var/*)
      die "refusing unsafe path: $p" ;;
  esac
  [ "$p" != "$HOME" ] || die "refusing home directory itself: $p"
  case "$p" in
    "$HOME/Library"|"$HOME/Library"/*)
      die "refusing path under ~/Library (user data location): $p" ;;
  esac
  rest="$p"
  ncomp=1
  while :; do
    case "$rest" in
      */*) comp="${rest%%/*}"; rest="${rest#*/}" ;;
      *) comp="$rest"; rest="" ;;
    esac
    ncomp=$((ncomp + 1))
    case "$comp" in
      .|..) die "path must not contain . or .. components: $p" ;;
      .ssh|.gnupg|.aws|credentials)
        die "path component '$comp' is a credential location; refusing: $p" ;;
      .env|.env.*)
        die "path component '$comp' is an environment file; refusing: $p" ;;
      *erpx_dev*|*erpx_stage*|*erpx_test*)
        die "path component '$comp' matches a shared dev cluster path; refusing: $p" ;;
    esac
    if [ -z "$rest" ]; then
      break
    fi
  done
  [ "$ncomp" -ge 3 ] || die "path needs at least 3 components (got $ncomp): $p"
  printf '%s' "$p"
}

chkparents() {
  p="$(dirname "$(abspath "$1")")"
  while :; do
    [ ! -L "$p" ] || die "path ancestor must not be a symlink: $p"
    case "$p" in
      /|.) break ;;
    esac
    p="$(dirname "$p")"
  done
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

plist_get() {
  if command -v plutil >/dev/null 2>&1; then
    plutil -extract "$2" raw "$1" 2>/dev/null
  elif command -v python3 >/dev/null 2>&1; then
    python3 -c 'import plistlib,sys; print(plistlib.load(open(sys.argv[1],"rb"))[sys.argv[2]])' "$1" "$2" 2>/dev/null
  else
    return 2
  fi
}

chkverfmt() {
  case "$1" in
    [0-9]*.[0-9]*.[0-9]*)
      case "$1" in
        *[!0-9.]*|*..*|*.*.*.*|*.) die "unsupported version '$1' in: $2 (expected X.Y.Z)" ;;
      esac
      ;;
    *) die "unsupported version '$1' in: $2 (expected X.Y.Z)" ;;
  esac
}

cmpver() {
  ca1="$(printf '%s' "$1" | cut -d. -f1)"
  ca2="$(printf '%s' "$1" | cut -d. -f2)"
  ca3="$(printf '%s' "$1" | cut -d. -f3)"
  cb1="$(printf '%s' "$2" | cut -d. -f1)"
  cb2="$(printf '%s' "$2" | cut -d. -f2)"
  cb3="$(printf '%s' "$2" | cut -d. -f3)"
  CMP=0
  if [ "$((10#$ca1))" -ne "$((10#$cb1))" ]; then
    if [ "$((10#$ca1))" -lt "$((10#$cb1))" ]; then CMP=-1; else CMP=1; fi
    return
  fi
  if [ "$((10#$ca2))" -ne "$((10#$cb2))" ]; then
    if [ "$((10#$ca2))" -lt "$((10#$cb2))" ]; then CMP=-1; else CMP=1; fi
    return
  fi
  if [ "$((10#$ca3))" -ne "$((10#$cb3))" ]; then
    if [ "$((10#$ca3))" -lt "$((10#$cb3))" ]; then CMP=-1; else CMP=1; fi
  fi
}

hash_of() {
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk 'NR==1 {print $1}'
  elif command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk 'NR==1 {print $1}'
  else
    die "no SHA-256 tool available to hash: $1"
  fi
}

disjoint() {
  case "$1" in
    "$2"|"$2"/*) die "$3 must not overlap: $1 vs $2" ;;
  esac
  case "$2" in
    "$1"/*) die "$3 must not overlap: $1 vs $2" ;;
  esac
}

find_verifier() {
  here="$(dirname "$(abspath "$0")")"
  VERIFY_SCRIPT="$here/verify-launcher-preview.sh"
  [ -f "$VERIFY_SCRIPT" ] || die "sibling verifier not found (required): $VERIFY_SCRIPT"
  [ ! -L "$VERIFY_SCRIPT" ] || die "sibling verifier must not be a symlink: $VERIFY_SCRIPT"
  [ -x "$VERIFY_SCRIPT" ] || die "sibling verifier is not executable: $VERIFY_SCRIPT"
}

bundle_info() {
  bpath="$1"
  case "$bpath" in
    *.app) ;;
    *) die "bundle path must end in .app: $bpath" ;;
  esac
  [ ! -L "$bpath" ] || die "bundle must not be a symlink: $bpath"
  [ -d "$bpath" ] || die "bundle not found: $bpath"
  chkparents "$bpath"
  bout="$("$VERIFY_SCRIPT" "$bpath")" || die "sibling verification failed: $bpath"
  case "$bout" in
    "OK $bpath "*) ;;
    *) die "unexpected sibling verifier output for: $bpath" ;;
  esac
  bplist="$bpath/Contents/Info.plist"
  command -v plutil >/dev/null 2>&1 || command -v python3 >/dev/null 2>&1 || die "plutil or python3 is required to read: $bplist"
  bid="$(plist_get "$bplist" CFBundleIdentifier)" || die "CFBundleIdentifier unreadable in: $bpath"
  bexe="$(plist_get "$bplist" CFBundleExecutable)" || die "CFBundleExecutable unreadable in: $bpath"
  bver="$(plist_get "$bplist" CFBundleShortVersionString)" || die "CFBundleShortVersionString unreadable in: $bpath"
  bmin="$(plist_get "$bplist" LSMinimumSystemVersion)" || die "LSMinimumSystemVersion unreadable in: $bpath"
  case "$bid$bexe" in
    *$'\n'*|*$'\r'*|*'='*) die "unsupported bundle identity values in: $bpath" ;;
  esac
  chkverfmt "$bver" "$bpath"
  printf -v "${2}_ID" '%s' "$bid"
  printf -v "${2}_EXE" '%s' "$bexe"
  printf -v "${2}_VER" '%s' "$bver"
  printf -v "${2}_MIN" '%s' "$bmin"
}

chk_match() {
  (bundle_info "$1" M >/dev/null 2>&1) || return 1
  [ "$(plist_get "$1/Contents/Info.plist" CFBundleIdentifier 2>/dev/null)" = "$2" ] || return 1
  [ "$(plist_get "$1/Contents/Info.plist" CFBundleExecutable 2>/dev/null)" = "$3" ] || return 1
  [ "$(plist_get "$1/Contents/Info.plist" CFBundleShortVersionString 2>/dev/null)" = "$4" ] || return 1
  [ "$(plist_get "$1/Contents/Info.plist" LSMinimumSystemVersion 2>/dev/null)" = "$5" ] || return 1
  return 0
}

restore_prev() {
  [ -e "$1" ] && [ ! -L "$1" ] || return 1
  chk_match "$1" "$2" "$3" "$4" "$5" || { warn "previous bundle failed verification against pre-publish snapshot; refusing automatic restore; left at: $1"; return 1; }
  mv "$1" "$DEST" || return 1
  return 0
}

state_read() {
  S_SCHEMA="none"
  S_ID=""
  S_EXE=""
  S_CUR=""
  S_FBV=""
  s_dest=""
  s_fb=""
  [ -e "$STATEPATH" ] || return 0
  [ ! -L "$STATEPATH" ] || die "state file must not be a symlink: $STATEPATH"
  [ -f "$STATEPATH" ] || die "state path is not a regular file: $STATEPATH"
  [ -s "$STATEPATH" ] || die "state file is empty (unsupported schema): $STATEPATH"
  seen_keys=""
  while IFS='=' read -r skey sval || [ -n "$skey" ]; do
    case "$skey" in
      schema|identifier|executable|destination|fallback|current_version|fallback_version) ;;
      *) die "unsupported state schema (unknown key '$skey'): $STATEPATH" ;;
    esac
    case " $seen_keys " in
      *" $skey "*) die "duplicate state key '$skey': $STATEPATH" ;;
    esac
    seen_keys="$seen_keys $skey"
    case "$skey" in
      schema) S_SCHEMA="$sval" ;;
      identifier) S_ID="$sval" ;;
      executable) S_EXE="$sval" ;;
      destination) s_dest="$sval" ;;
      fallback) s_fb="$sval" ;;
      current_version) S_CUR="$sval" ;;
      fallback_version) S_FBV="$sval" ;;
    esac
  done < "$STATEPATH"
  [ -n "$S_SCHEMA" ] && [ -n "$S_ID" ] && [ -n "$S_EXE" ] && [ -n "$s_dest" ] && [ -n "$s_fb" ] && [ -n "$S_CUR" ] && [ -n "$S_FBV" ] || die "incomplete state file (unsupported schema): $STATEPATH"
  [ "$S_SCHEMA" = "1" ] || die "unsupported state schema '${S_SCHEMA}' (expected 1): $STATEPATH"
  [ "$s_dest" = "$(basename "$DEST")" ] || die "state destination '${s_dest}' does not match destination bundle: $DEST"
  [ "$s_fb" = "$(basename "$FBPATH")" ] || die "state fallback '${s_fb}' does not match fallback bundle: $FBPATH"
  chkverfmt "$S_CUR" "$STATEPATH"
  chkverfmt "$S_FBV" "$STATEPATH"
}

state_prepare() {
  STATETMP="$(mktemp "$PARENT/.erpx-state.XXXXXX")" || die "cannot create state staging file in: $PARENT"
  cat > "$STATETMP" <<EOF
schema=1
identifier=$D_ID
executable=$D_EXE
destination=$(basename "$DEST")
fallback=$(basename "$FBPATH")
current_version=$1
fallback_version=$2
EOF
  chmod 0644 "$STATETMP"
  grep -qx 'schema=1' "$STATETMP" || die "prepared state file is invalid: $STATETMP"
  [ -s "$STATETMP" ] || die "prepared state file is empty: $STATETMP"
}

state_commit() {
  if mv "$STATETMP" "$STATEPATH"; then
    STATETMP=""
  else
    warn "published but could not update state file; previous state (if any) retained at: $STATEPATH"
  fi
}

lock_acquire() {
  LOCK="$PARENT/.${BASE}.preview-upgrade.lock"
  if [ -e "$LOCK" ] || [ -L "$LOCK" ]; then
    die "another preview upgrade/rollback holds the lock (or a stale lock remains): $LOCK"
  fi
  mkdir "$LOCK" || die "cannot acquire lock (simultaneous mutation?): $LOCK"
  LOCK_HELD=1
  printf '%s\n' "$$" > "$LOCK/pid" || die "cannot write lock pid: $LOCK"
}

lock_release() {
  if [ "$LOCK_HELD" = 1 ] && [ -n "$LOCK" ]; then
    case "$LOCK" in
      "$PARENT"/.*.preview-upgrade.lock)
        if [ -d "$LOCK" ] && [ ! -L "$LOCK" ]; then
          rm -f "$LOCK/pid"
          rmdir "$LOCK" || warn "could not remove lock: $LOCK"
        else
          warn "lock is not a real directory; left at: $LOCK"
        fi
        ;;
      *) warn "lock path outside expected pattern; left at: $LOCK" ;;
    esac
  fi
  LOCK_HELD=0
}

cleanup_stage() {
  if [ -n "$STAGE" ]; then
    case "$STAGE" in
      "$PARENT"/.erpx-upgrade.*)
        if [ -d "$STAGE" ] && [ ! -L "$STAGE" ]; then
          rm -rf "$STAGE" || warn "could not remove staging directory: $STAGE"
        else
          warn "staging path is not a real directory; left at: $STAGE"
        fi
        ;;
      *) warn "staging path outside expected pattern; left at: $STAGE" ;;
    esac
    STAGE=""
  fi
  if [ -n "$STATETMP" ]; then
    case "$STATETMP" in
      "$PARENT"/.erpx-state.*)
        if [ ! -L "$STATETMP" ]; then
          rm -f "$STATETMP" || warn "could not remove state staging file: $STATETMP"
        else
          warn "state staging file is a symlink; left at: $STATETMP"
        fi
        ;;
      *) warn "state staging path outside expected pattern; left at: $STATETMP" ;;
    esac
    STATETMP=""
  fi
}

on_exit() {
  cleanup_stage
  lock_release
  true
}

rollback_catch() {
  trap - INT TERM
  if [ "$PUB_RESTORE" = 1 ] && [ -n "$PUB_ASIDE" ] && [ -e "$PUB_ASIDE" ]; then
    if [ -e "$DEST" ] && [ "$PUB_ASIDE" != "$DEST" ]; then
      reject_dest "$DEST" || warn "interrupted; unverified bundle could not be moved aside from: $DEST"
    fi
    if [ ! -e "$DEST" ] && restore_prev "$PUB_ASIDE" "$D_ID" "$D_EXE" "$D_VER" "$D_MIN"; then
      PUB_ASIDE=""
      PUB_RESTORE=0
    elif [ -e "$PUB_ASIDE" ]; then
      warn "interrupted; previous bundle stranded at: $PUB_ASIDE"
    fi
  elif [ -n "$PUB_ASIDE" ] && [ -e "$PUB_ASIDE" ]; then
    warn "interrupted; retained bundle copy left at: $PUB_ASIDE"
  fi
  cleanup_stage
  lock_release
  exit "$1"
}

trash_aside() {
  tsrc="$1"
  [ -e "$tsrc" ] || return 0
  tpath="$(mktemp -d "$PARENT/.erpx-trash.XXXXXX")" || { warn "cannot create trash staging for rejected bundle: $tsrc"; return 1; }
  rmdir "$tpath" || { warn "cannot prepare trash path for rejected bundle: $tsrc"; return 1; }
  mv "$tsrc" "$tpath" || { warn "cannot move rejected bundle aside: $tsrc"; return 1; }
  case "$tpath" in
    "$PARENT"/.erpx-trash.*)
      if [ ! -L "$tpath" ]; then
        rm -rf "$tpath" || warn "could not remove rejected bundle copy: $tpath"
      else
        warn "rejected bundle copy is a symlink; left at: $tpath"
      fi
      ;;
    *) warn "rejected bundle copy left at: $tpath" ;;
  esac
  return 0
}

reject_dest() {
  trash_aside "$1" && return 0
  [ -n "$STAGE" ] && [ -d "$STAGE" ] && [ ! -L "$STAGE" ] || return 1
  [ ! -e "$STAGE/rejected.app" ] || return 1
  mv "$1" "$STAGE/rejected.app"
}

chk_upgrade_pair() {
  [ "$N_ID" = "$D_ID" ] || die "identifier mismatch (unsupported schema): destination '${D_ID}' != next '${N_ID}'"
  [ "$N_EXE" = "$D_EXE" ] || die "executable mismatch (unsupported schema): destination '${D_EXE}' != next '${N_EXE}'"
  [ "$N_MIN" = "$D_MIN" ] || die "unsupported schema: minimum OS differs: destination '${D_MIN}' != next '${N_MIN}'"
  cmpver "$N_VER" "$D_VER"
  [ "$CMP" = 1 ] || die "upgrade requires next version greater than destination version (${N_VER} <= ${D_VER}); use --rollback for older bundles"
}

chk_rollback_pair() {
  [ "$F_ID" = "$D_ID" ] || die "identifier mismatch (unsupported schema): destination '${D_ID}' != fallback '${F_ID}'"
  [ "$F_EXE" = "$D_EXE" ] || die "executable mismatch (unsupported schema): destination '${D_EXE}' != fallback '${F_EXE}'"
  [ "$F_MIN" = "$D_MIN" ] || die "unsupported schema: minimum OS differs: destination '${D_MIN}' != fallback '${F_MIN}'"
  cmpver "$F_VER" "$D_VER"
  [ "$CMP" = -1 ] || die "rollback requires fallback version older than destination version (${F_VER} >= ${D_VER})"
}

chk_state_identity() {
  if [ "$S_SCHEMA" = 1 ]; then
    [ "$S_ID" = "$D_ID" ] || die "state identifier mismatch (unsupported schema): $STATEPATH"
    [ "$S_EXE" = "$D_EXE" ] || die "state executable mismatch (unsupported schema): $STATEPATH"
  fi
}

do_status() {
  bundle_info "$DEST" D
  fb_ver="none"
  if [ -e "$FBPATH" ] || [ -L "$FBPATH" ]; then
    bundle_info "$FBPATH" F
    [ "$F_ID" = "$D_ID" ] || die "fallback identifier mismatch (unsupported schema): $FBPATH"
    [ "$F_EXE" = "$D_EXE" ] || die "fallback executable mismatch (unsupported schema): $FBPATH"
    [ "$F_MIN" = "$D_MIN" ] || die "unsupported schema: fallback minimum OS differs: $FBPATH"
    fb_ver="$F_VER"
  fi
  state_read
  chk_state_identity
  printf 'OK %s %s %s %s arm64\n' "$DEST" "$D_ID" "$D_EXE" "$D_VER"
  printf 'fallback=%s version=%s\n' "$FBPATH" "$fb_ver"
  printf 'state_schema=%s\n' "$S_SCHEMA"
}

do_upgrade() {
  bundle_info "$DEST" D
  bundle_info "$NEXT" N
  chk_upgrade_pair
  if [ -e "$FBPATH" ] || [ -L "$FBPATH" ]; then
    bundle_info "$FBPATH" F
    [ "$F_ID" = "$D_ID" ] || die "existing fallback identifier mismatch (unsupported schema): $FBPATH"
    [ "$F_EXE" = "$D_EXE" ] || die "existing fallback executable mismatch (unsupported schema): $FBPATH"
    die "fallback already exists (retained previous bundle); roll back first or remove it manually: $FBPATH"
  fi
  state_read
  chk_state_identity
  if [ "$DRY" = 1 ]; then
    printf 'PLAN mode=upgrade\n'
    printf 'PLAN destination=%s version=%s\n' "$DEST" "$D_VER"
    printf 'PLAN next=%s version=%s\n' "$NEXT" "$N_VER"
    printf 'PLAN fallback=%s version=%s\n' "$FBPATH" "$D_VER"
    printf 'PLAN state=%s schema=%s\n' "$STATEPATH" "$S_SCHEMA"
    printf 'PLAN unsigned preview; not installed; not signed; binaries not executed\n'
    return
  fi
  lock_acquire
  trap 'rollback_catch 130' INT
  trap 'rollback_catch 143' TERM
  chkparents "$DEST"
  chkparents "$NEXT"
  chkparents "$FBPATH"
  bundle_info "$DEST" D
  bundle_info "$NEXT" N
  chk_upgrade_pair
  if [ -e "$FBPATH" ] || [ -L "$FBPATH" ]; then
    die "fallback appeared during upgrade; refusing to overwrite the retained bundle: $FBPATH"
  fi
  state_read
  chk_state_identity
  STAGE="$(mktemp -d "$PARENT/.erpx-upgrade.XXXXXX")" || die "cannot create staging directory in: $PARENT"
  [ -d "$STAGE" ] && [ ! -L "$STAGE" ] || die "staging directory must not be a symlink: $STAGE"
  STAGEAPP="$STAGE/$BASE.app"
  cp -Rp "$NEXT" "$STAGEAPP" || die "cannot stage next bundle copy: $NEXT"
  [ -d "$STAGEAPP" ] && [ ! -L "$STAGEAPP" ] || die "staged bundle must not be a symlink: $STAGEAPP"
  bundle_info "$STAGEAPP" S
  [ "$S_ID" = "$N_ID" ] && [ "$S_EXE" = "$N_EXE" ] && [ "$S_VER" = "$N_VER" ] && [ "$S_MIN" = "$N_MIN" ] || die "staged bundle does not match next bundle snapshot: $STAGEAPP"
  [ "$(hash_of "$STAGEAPP/Contents/MacOS/$N_EXE")" = "$(hash_of "$NEXT/Contents/MacOS/$N_EXE")" ] || die "staged executable does not match next bundle snapshot: $STAGEAPP"
  state_prepare "$N_VER" "$D_VER"
  chkparents "$DEST"
  [ -d "$DEST" ] && [ ! -L "$DEST" ] || die "destination changed during upgrade; refusing to publish: $DEST"
  PUB_ASIDE="$FBPATH"
  PUB_RESTORE=0
  mv "$DEST" "$FBPATH" || die "cannot move current bundle aside to fallback: $DEST"
  PUB_RESTORE=1
  if ! mv "$STAGEAPP" "$DEST"; then
    if restore_prev "$FBPATH" "$D_ID" "$D_EXE" "$D_VER" "$D_MIN"; then
      PUB_ASIDE=""
      PUB_RESTORE=0
      die "cannot publish next bundle; previous bundle verified and restored: $DEST"
    fi
    die "cannot publish next bundle; previous bundle stranded at: $FBPATH"
  fi
  STAGEAPP=""
  if ! chk_match "$DEST" "$N_ID" "$N_EXE" "$N_VER" "$N_MIN"; then
    if reject_dest "$DEST"; then
      :
    else
      die "post-publish verification failed; rejected bundle remains at: $DEST; previous bundle retained at: $FBPATH"
    fi
    if [ ! -e "$DEST" ] && restore_prev "$FBPATH" "$D_ID" "$D_EXE" "$D_VER" "$D_MIN"; then
      PUB_ASIDE=""
      PUB_RESTORE=0
      die "post-publish verification failed; previous bundle verified and restored: $DEST"
    fi
    die "post-publish verification failed; rejected bundle removed but previous bundle stranded at: $FBPATH"
  fi
  PUB_RESTORE=0
  PUB_ASIDE=""
  state_commit
  printf 'OK upgraded %s %s -> %s\n' "$DEST" "$D_VER" "$N_VER"
  printf 'Fallback retained: %s (%s)\n' "$FBPATH" "$D_VER"
  printf 'Not installed to any system location; bundle binaries were not executed.\n'
}

do_rollback() {
  bundle_info "$DEST" D
  [ -d "$FBPATH" ] || die "no retained fallback bundle for rollback: $FBPATH"
  [ ! -L "$FBPATH" ] || die "fallback bundle must not be a symlink: $FBPATH"
  bundle_info "$FBPATH" F
  chk_rollback_pair
  state_read
  chk_state_identity
  if [ "$DRY" = 1 ]; then
    printf 'PLAN mode=rollback\n'
    printf 'PLAN destination=%s version=%s\n' "$DEST" "$D_VER"
    printf 'PLAN fallback=%s version=%s\n' "$FBPATH" "$F_VER"
    printf 'PLAN fallback_after=%s version=%s\n' "$FBPATH" "$D_VER"
    printf 'PLAN state=%s schema=%s\n' "$STATEPATH" "$S_SCHEMA"
    printf 'PLAN unsigned preview; not installed; not signed; binaries not executed\n'
    return
  fi
  lock_acquire
  trap 'rollback_catch 130' INT
  trap 'rollback_catch 143' TERM
  chkparents "$DEST"
  chkparents "$FBPATH"
  bundle_info "$DEST" D
  [ -d "$FBPATH" ] && [ ! -L "$FBPATH" ] || die "fallback bundle changed during rollback: $FBPATH"
  bundle_info "$FBPATH" F
  chk_rollback_pair
  state_read
  chk_state_identity
  OLDKEEP="$(mktemp -d "$PARENT/.erpx-old.XXXXXX")" || die "cannot create backup staging in: $PARENT"
  rmdir "$OLDKEEP" || die "cannot prepare backup path in: $PARENT"
  state_prepare "$F_VER" "$D_VER"
  PUB_ASIDE="$OLDKEEP"
  PUB_RESTORE=0
  mv "$DEST" "$OLDKEEP" || die "cannot move current bundle aside: $DEST"
  PUB_RESTORE=1
  if ! mv "$FBPATH" "$DEST"; then
    if restore_prev "$OLDKEEP" "$D_ID" "$D_EXE" "$D_VER" "$D_MIN"; then
      PUB_ASIDE=""
      PUB_RESTORE=0
      die "cannot publish rollback bundle; current bundle verified and restored: $DEST"
    fi
    die "cannot publish rollback bundle; current bundle stranded at: $OLDKEEP"
  fi
  PUB_RESTORE=0
  if ! mv "$OLDKEEP" "$FBPATH"; then
    die "destination rolled back to ${F_VER} but newer bundle could not be retained as fallback; stranded at: $OLDKEEP"
  fi
  PUB_ASIDE=""
  pub_ok=1
  chk_match "$DEST" "$F_ID" "$F_EXE" "$F_VER" "$F_MIN" || pub_ok=0
  chk_match "$FBPATH" "$D_ID" "$D_EXE" "$D_VER" "$D_MIN" || pub_ok=0
  if [ "$pub_ok" = 0 ]; then
    SAVED="$(mktemp -d "$PARENT/.erpx-old.XXXXXX" 2>/dev/null || true)"
    if [ -n "$SAVED" ]; then
      rmdir "$SAVED" || SAVED=""
    fi
    if [ -n "$SAVED" ] && [ -e "$DEST" ] && [ -e "$FBPATH" ] && mv "$DEST" "$SAVED" && mv "$FBPATH" "$DEST" && mv "$SAVED" "$FBPATH"; then
      if chk_match "$DEST" "$D_ID" "$D_EXE" "$D_VER" "$D_MIN" && chk_match "$FBPATH" "$F_ID" "$F_EXE" "$F_VER" "$F_MIN"; then
        die "post-publish verification failed; swap reversed and both bundles re-verified: $DEST"
      fi
      die "post-publish verification failed; swap reversed but re-verification failed; bundles left at: $DEST $FBPATH"
    fi
    warn "post-publish verification failed after rollback swap; bundles left in place for inspection: $DEST $FBPATH"
    if [ -n "$SAVED" ] && [ -e "$SAVED" ]; then
      warn "interrupted swap bundle retained at: $SAVED"
    fi
    die "post-publish verification failed after rollback swap: $DEST"
  fi
  state_commit
  printf 'OK rolled back %s %s -> %s\n' "$DEST" "$D_VER" "$F_VER"
  printf 'Fallback retained: %s (%s)\n' "$FBPATH" "$D_VER"
  printf 'Not installed to any system location; bundle binaries were not executed.\n'
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --destination)
      dup "$1"
      [ "$#" -ge 2 ] || die "--destination needs a value"
      val "$1" "$2"
      DEST="$2"
      shift 2
      ;;
    --next)
      dup "$1"
      [ "$#" -ge 2 ] || die "--next needs a value"
      val "$1" "$2"
      NEXT="$2"
      shift 2
      ;;
    --fallback)
      dup "$1"
      [ "$#" -ge 2 ] || die "--fallback needs a value"
      val "$1" "$2"
      FALLBACK="$2"
      shift 2
      ;;
    --rollback)
      dup "$1"
      ROLLBACK=1
      shift
      ;;
    --status)
      dup "$1"
      STATUS=1
      shift
      ;;
    --dry-run)
      dup "$1"
      DRY=1
      shift
      ;;
    -*)
      die "unknown option: $1 (try --help)"
      ;;
    *)
      die "unexpected argument: $1 (try --help)"
      ;;
  esac
done

[ -n "$DEST" ] || die "--destination is required (try --help)"
if [ "$STATUS" = 1 ]; then
  [ "$ROLLBACK" = 0 ] && [ -z "$NEXT" ] && [ "$DRY" = 0 ] || die "--status cannot combine with --rollback, --next or --dry-run"
elif [ "$ROLLBACK" = 1 ]; then
  [ -z "$NEXT" ] || die "--rollback cannot combine with --next"
else
  [ -n "$NEXT" ] || die "--next is required for upgrade (or pass --rollback or --status)"
fi

find_verifier

DEST="$(chkpath "$DEST")"
case "$DEST" in
  *.app) ;;
  *) die "--destination must end in .app: $DEST" ;;
esac
[ -n "$NEXT" ] && NEXT="$(chkpath "$NEXT")"
if [ -n "$NEXT" ]; then
  case "$NEXT" in
    *.app) ;;
    *) die "--next must end in .app: $NEXT" ;;
  esac
fi
PARENT="$(dirname "$DEST")"
BASE="$(basename "$DEST")"
BASE="${BASE%.app}"
case "$BASE" in
  '') die "invalid --destination basename: $DEST" ;;
esac
[ -d "$PARENT" ] || die "destination parent directory does not exist: $PARENT"
[ ! -L "$PARENT" ] || die "destination parent must not be a symlink: $PARENT"
if [ -n "$FALLBACK" ]; then
  FBPATH="$(chkpath "$FALLBACK")"
else
  FBPATH="$PARENT/$BASE.fallback.app"
fi
case "$FBPATH" in
  *.app) ;;
  *) die "--fallback must end in .app: $FBPATH" ;;
esac
[ "$(dirname "$FBPATH")" = "$PARENT" ] || die "--fallback must be in the same directory as --destination: $FBPATH"
STATEPATH="$PARENT/.${BASE}.preview-upgrade.state"
disjoint "$DEST" "$FBPATH" "--destination/--fallback"
if [ -n "$NEXT" ]; then
  disjoint "$DEST" "$NEXT" "--destination/--next"
  disjoint "$NEXT" "$FBPATH" "--next/--fallback"
fi
[ ! -L "$DEST" ] || die "--destination must not be a symlink: $DEST"
if [ ! -e "$DEST" ] && { [ -e "$FBPATH" ] || [ -L "$FBPATH" ]; }; then
  die "destination missing; retained fallback bundle at: $FBPATH (manual restore: mv '$FBPATH' '$DEST')"
fi

trap on_exit EXIT

if [ "$STATUS" = 1 ]; then
  do_status
elif [ "$ROLLBACK" = 1 ]; then
  do_rollback
else
  do_upgrade
fi
