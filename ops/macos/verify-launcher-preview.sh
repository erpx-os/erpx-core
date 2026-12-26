#!/usr/bin/env bash
set -euo pipefail

APP=""
WID=""
WEXE=""
WVER=""
WMIN=""
SEEN=""

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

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
Usage: verify-launcher-preview.sh PATH.app [options]

Standalone offline integrity check for an existing unsigned preview
bundle produced by package-launcher-preview.sh. Reads only: the bundle
binary is never executed, and nothing is written, installed or signed.

  PATH.app            Bundle to verify (required, must end in .app)
  --identifier ID     Expected CFBundleIdentifier
  --executable NAME   Expected CFBundleExecutable
  --version X.Y.Z     Expected CFBundleShortVersionString and CFBundleVersion
  --min-os X.Y        Expected LSMinimumSystemVersion
  -h, --help          Show this help

Checks: bundle path has no .. traversal; the bundle and every entry
inside it are symlink-free regular files or directories; the names
inside the bundle carry no newline, carriage return or backslash;
Contents/Info.plist parses and its identifier, executable name, bundle
name, package type and versions match the preview identity; a declared
icon file is present in Contents/Resources; Contents/MacOS holds
exactly the declared executable; Contents/Resources/preview.sha256
lists exactly the bundle files and every SHA-256 matches; the
executable is a thin Mach-O 64-bit arm64 executable (MH_EXECUTE),
inspected from its header and file type, never run.
Prints "OK <bundle> <identifier> <executable> arm64" and exits 0 on
success; prints ERROR to stderr and exits 1 on any failure.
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

chkident() {
  case "$1" in
    *[!A-Za-z0-9.-]*|.*|*..*|*.) die "invalid bundle identifier: $1" ;;
    *.*) ;;
    *) die "bundle identifier needs at least one dot: $1" ;;
  esac
  oldifs="$IFS"
  IFS=.
  for part in $1; do
    case "$part" in
      ''|-|-*|*-) IFS="$oldifs"; die "invalid bundle identifier label in: $1" ;;
    esac
  done
  IFS="$oldifs"
}

chkver() {
  case "$1" in
    [0-9]*.[0-9]*.[0-9]*)
      case "$1" in
        *[!0-9.]*|*..*|*.*.*.*|*.) die "invalid version '$1' (expected X.Y.Z)" ;;
      esac
      ;;
    *) die "invalid version '$1' (expected X.Y.Z)" ;;
  esac
}

chkmin() {
  case "$1" in
    [0-9]*.[0-9]*)
      case "$1" in
        *[!0-9.]*|*..*|*.*.*.*|*.) die "invalid min-os '$1' (expected X.Y)" ;;
      esac
      ;;
    *) die "invalid min-os '$1' (expected X.Y)" ;;
  esac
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

chkarch() {
  b="$1"
  nhave=0
  nfail=0
  if command -v python3 >/dev/null 2>&1; then
    nhave=$((nhave + 1))
    python3 -c 'import struct,sys
d=open(sys.argv[1],"rb").read(32)
if len(d)<32: sys.exit(1)
magic,cpu,sub,typ=struct.unpack("<IIII",d[:16])
sys.exit(0 if (magic==0xFEEDFACF and cpu==0x0100000C and typ==2) else 1)' "$b" 2>/dev/null || nfail=$((nfail + 1))
  fi
  if command -v file >/dev/null 2>&1; then
    nhave=$((nhave + 1))
    fo="$(file -b "$b" 2>/dev/null || true)"
    case "$fo" in
      *"Mach-O 64-bit"*arm64*executable*|*"Mach-O 64-bit"*executable*arm64*)
        case "$fo" in
          *"shared library"*|*universal*|*object*) nfail=$((nfail + 1)) ;;
        esac
        ;;
      *) nfail=$((nfail + 1)) ;;
    esac
  fi
  [ "$nhave" -ge 1 ] || die "python3 or file is required to check arm64 binary type: $b"
  [ "$nfail" = 0 ] || die "bundle executable is not a thin arm64 Mach-O executable: $b"
}

chkmanifest() {
  mapp="$1"
  mexe="$2"
  man="$mapp/Contents/Resources/preview.sha256"
  [ -f "$man" ] || die "missing preview checksum manifest: $man"
  [ ! -L "$man" ] || die "preview checksum manifest must not be a symlink: $man"
  [ -s "$man" ] || die "empty preview checksum manifest: $man"
  if grep -Eqv '^[0-9a-f]{64}[ ][ *]\./Contents/' "$man"; then
    die "malformed preview checksum manifest: $man"
  fi
  if grep -Eq '\.\./|\\' "$man"; then
    die "unsafe path in preview checksum manifest: $man"
  fi
  if grep -Eq '//' "$man"; then
    die "unsafe path in preview checksum manifest: $man"
  fi
  [ -z "$(LC_ALL=C cut -c67- "$man" | LC_ALL=C sort | uniq -d)" ] || die "duplicate path in preview checksum manifest: $man"
  listed="$(LC_ALL=C cut -c67- "$man" | LC_ALL=C sort)"
  while IFS= read -r mp; do
    case "$mp" in
      "./Contents/Info.plist"|"./Contents/MacOS/$mexe") ;;
      "./Contents/Resources/"?*)
        [ "$mp" != "./Contents/Resources/preview.sha256" ] || die "preview checksum manifest must not list itself: $man"
        ;;
      *) die "unexpected bundle file in preview checksum manifest: $mp" ;;
    esac
  done <<< "$listed"
  if [ "$(cd "$mapp" && find . -iname preview.sha256 -print)" != "./Contents/Resources/preview.sha256" ]; then
    die "preview checksum manifest path is not unique: $mapp"
  fi
  actual="$(cd "$mapp" && find . -type f ! -path "./Contents/Resources/preview.sha256" -print | LC_ALL=C sort)"
  [ "$actual" = "$listed" ] || die "preview checksum manifest does not list exactly the bundle files: $mapp"
  if command -v shasum >/dev/null 2>&1; then
    (cd "$mapp" && shasum -a 256 -c "Contents/Resources/preview.sha256" >/dev/null 2>&1) || die "bundle checksum mismatch: $mapp"
  elif command -v sha256sum >/dev/null 2>&1; then
    (cd "$mapp" && sha256sum -c "Contents/Resources/preview.sha256" >/dev/null 2>&1) || die "bundle checksum mismatch: $mapp"
  else
    die "no SHA-256 tool available to verify: $mapp"
  fi
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --identifier)
      dup "$1"
      [ "$#" -ge 2 ] || die "$1 needs a value"
      val "$1" "$2"
      WID="$2"
      shift 2
      ;;
    --executable)
      dup "$1"
      [ "$#" -ge 2 ] || die "$1 needs a value"
      val "$1" "$2"
      WEXE="$2"
      shift 2
      ;;
    --version)
      dup "$1"
      [ "$#" -ge 2 ] || die "$1 needs a value"
      val "$1" "$2"
      WVER="$2"
      shift 2
      ;;
    --min-os)
      dup "$1"
      [ "$#" -ge 2 ] || die "$1 needs a value"
      val "$1" "$2"
      WMIN="$2"
      shift 2
      ;;
    --*)
      die "unknown option: $1 (try --help)"
      ;;
    *)
      [ -z "$APP" ] || die "unexpected extra argument: $1"
      APP="$1"
      shift
      ;;
  esac
done

[ -n "$APP" ] || die "bundle path required (try --help)"
if [ -n "$WID" ]; then
  chkident "$WID"
fi
if [ -n "$WEXE" ]; then
  case "$WEXE" in
    ''|*/*|*\\*|.|..) die "invalid --executable '$WEXE'" ;;
  esac
fi
if [ -n "$WVER" ]; then
  chkver "$WVER"
fi
if [ -n "$WMIN" ]; then
  chkmin "$WMIN"
fi
case "$APP" in
  *$'\n'*|*$'\r'*|*\\*) die "invalid bundle path: $APP" ;;
esac
app="$(abspath "$APP")"
rest="$app"
while :; do
  case "$rest" in
    */*) comp="${rest%%/*}"; rest="${rest#*/}" ;;
    *) comp="$rest"; rest="" ;;
  esac
  [ "$comp" != ".." ] || die "bundle path must not contain .. elements: $APP"
  [ -n "$rest" ] || break
done
case "$app" in
  *.app) ;;
  *) die "bundle path must end in .app: $app" ;;
esac
[ -d "$app" ] || die "bundle not found: $app"
[ ! -L "$app" ] || die "bundle must not be a symlink: $app"
for d in Contents Contents/MacOS Contents/Resources; do
  [ -d "$app/$d" ] || die "missing bundle directory $d in: $app"
  [ ! -L "$app/$d" ] || die "bundle directory must not be a symlink: $d in: $app"
done
[ -z "$(find "$app" -type l -print -quit 2>/dev/null)" ] || die "bundle must not contain symlinks: $app"
[ -z "$(find "$app" ! -type d ! -type f -print -quit 2>/dev/null)" ] || die "bundle must not contain non-regular entries: $app"
while IFS= read -r -d '' entry; do
  case "$entry" in
    *$'\n'*|*$'\r'*|*\\*)
      die "bundle file name with newline, carriage return or backslash: $app"
      ;;
  esac
done < <(find "$app" -print0 2>/dev/null)

plist="$app/Contents/Info.plist"
[ -f "$plist" ] || die "missing Contents/Info.plist in: $app"
[ ! -L "$plist" ] || die "Info.plist must not be a symlink: $app"
[ -s "$plist" ] || die "empty Contents/Info.plist in: $app"
command -v plutil >/dev/null 2>&1 || command -v python3 >/dev/null 2>&1 || die "plutil or python3 is required to verify: $plist"
lintp "$plist" || die "Info.plist does not parse: $plist"
exe="$(plist_get "$plist" CFBundleExecutable)" || die "CFBundleExecutable unreadable in: $plist"
idv="$(plist_get "$plist" CFBundleIdentifier)" || die "CFBundleIdentifier unreadable in: $plist"
chkident "$idv"
namev="$(plist_get "$plist" CFBundleName)" || die "CFBundleName unreadable in: $plist"
case "$exe" in
  ''|*/*|*\\*|.|..) die "invalid CFBundleExecutable '$exe' in: $plist" ;;
esac
[ "$namev" = "$exe" ] || die "CFBundleName does not match CFBundleExecutable in: $plist"
ptype="$(plist_get "$plist" CFBundlePackageType)" || die "CFBundlePackageType unreadable in: $plist"
[ "$ptype" = "APPL" ] || die "CFBundlePackageType is not APPL in: $plist"
sver="$(plist_get "$plist" CFBundleShortVersionString)" || die "CFBundleShortVersionString unreadable in: $plist"
bver="$(plist_get "$plist" CFBundleVersion)" || die "CFBundleVersion unreadable in: $plist"
chkver "$sver"
chkver "$bver"
[ "$sver" = "$bver" ] || die "bundle versions differ in: $plist"
minos="$(plist_get "$plist" LSMinimumSystemVersion)" || die "LSMinimumSystemVersion unreadable in: $plist"
chkmin "$minos"
if [ -n "$WID" ]; then
  [ "$idv" = "$WID" ] || die "bundle identifier '$idv' != expected '$WID': $app"
fi
if [ -n "$WEXE" ]; then
  [ "$exe" = "$WEXE" ] || die "bundle executable '$exe' != expected '$WEXE': $app"
fi
if [ -n "$WVER" ]; then
  [ "$sver" = "$WVER" ] || die "bundle version '$sver' != expected '$WVER': $app"
fi
if [ -n "$WMIN" ]; then
  [ "$minos" = "$WMIN" ] || die "bundle minimum OS '$minos' != expected '$WMIN': $app"
fi

bin="$app/Contents/MacOS/$exe"
[ -f "$bin" ] || die "bundle executable missing: $bin"
[ ! -L "$bin" ] || die "bundle executable must not be a symlink: $bin"
[ -x "$bin" ] || die "bundle executable is not executable: $bin"
[ -s "$bin" ] || die "bundle executable is empty: $bin"
mfiles="$(find "$app/Contents/MacOS" -type f -print 2>/dev/null)"
[ "$mfiles" = "$bin" ] || die "Contents/MacOS must contain exactly the declared executable: $app"
if iconv="$(plist_get "$plist" CFBundleIconFile 2>/dev/null)"; then
  case "$iconv" in
    ''|*/*|*\\*|.|..) die "invalid CFBundleIconFile '$iconv' in: $plist" ;;
  esac
  [ "$iconv" = "$exe.icns" ] || die "CFBundleIconFile mismatch in: $plist"
  iconf="$app/Contents/Resources/$iconv"
  [ -f "$iconf" ] || die "bundle icon missing: $iconf"
  [ ! -L "$iconf" ] || die "bundle icon must not be a symlink: $iconf"
  [ -s "$iconf" ] || die "bundle icon is empty: $iconf"
fi

chkarch "$bin"
chkmanifest "$app" "$exe"
printf 'OK %s %s %s arm64\n' "$APP" "$idv" "$exe"
