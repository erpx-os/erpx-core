#!/usr/bin/env bash
set -euo pipefail

BIN=""
OUT=""
VERIFY=""
NAME="ERPX"
IDENT="com.erpx.launcher.preview"
VER="0.1.0"
MINOS="13.0"
ICON=""
RES=""
REPLACE=0
DRY=0
BUILD=0
TDIR=""
SEEN=""
STAGE=""
OLD=""
BINSTAMP=""
ICONSTAMP=""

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
Usage: package-launcher-preview.sh --binary PATH --output PATH.app [options]
       package-launcher-preview.sh --build --output PATH.app [options]
       package-launcher-preview.sh --verify PATH.app

  --binary PATH       Prebuilt erpx-launcher binary (never built here)
  --build             Build erpx-launcher with blitz feature, then package it
  --target-dir DIR    Dedicated ignored build output for --build
                      (default: .scratch/dev/p01-p08/mac/package-target in repo)
  --output PATH.app   Bundle to create (must not already exist)
  --verify PATH.app   Strictly validate a preview bundle (manifest required); writes nothing
  --name NAME         Bundle and executable name (default: ERPX)
  --identifier ID     CFBundleIdentifier (default: com.erpx.launcher.preview)
  --version X.Y.Z     Bundle version (default: 0.1.0)
  --min-os X.Y        LSMinimumSystemVersion (default: 13.0)
  --icon PATH.icns    Optional bundle icon, copied into Resources
  --resources DIR     Optional resource tree, copied into Resources (regular files only)
  --replace           Replace an existing bundle with the same identifier
  --dry-run           Validate inputs and print the plan; writes nothing
  -h, --help          Show this help

Opt-in local preview only: nothing is installed into system locations,
nothing is signed, and nothing is deployed. The bundle is unsigned.
EOF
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
  p="$(abspath "$1")"
  case "$p" in
    /|/Applications|/Applications/*|/Library|/Library/*|/System|/System/*|/usr|/usr/*|/bin|/bin/*|/sbin|/sbin/*|/etc|/etc/*|/var|/var/*)
      die "refusing unsafe path: $p" ;;
  esac
  [ "$p" != "$HOME" ] || die "refusing home directory itself: $p"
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

ci_has() {
  want="$(printf '%s' "$2" | LC_ALL=C tr '[:upper:]' '[:lower:]')"
  while IFS= read -r entry; do
    base="$(basename "$entry")"
    low="$(printf '%s' "$base" | LC_ALL=C tr '[:upper:]' '[:lower:]')"
    if [ "$low" = "$want" ]; then
      return 0
    fi
  done < <(find "$1" -maxdepth 1 -mindepth 1 -print 2>/dev/null)
  return 1
}

scanres() {
  bad="$(find "$1" \( -iname ".env" -o -iname ".env.*" -o -iname "*.pem" -o -iname "*.key" -o -iname "*.p12" -o -iname "*.keystore" -o -iname "id_rsa*" -o -iname "id_ed*" -o -iname "id_ecdsa*" -o -iname "id_dsa*" -o -iname "*credential*" -o -iname "*secret*" -o -iname "*token*" -o -iname ".ssh" -o -iname ".gnupg" -o -iname ".aws" \) -print -quit 2>/dev/null)"
  [ -z "$bad" ] || die "refusing credential-like file in --resources: $bad"
  bad="$(find "$1" ! -type d ! -type f -print -quit 2>/dev/null)"
  [ -z "$bad" ] || die "refusing non-regular entry in --resources: $bad"
  while IFS= read -r -d '' entry; do
    case "$entry" in
      *$'\n'*|*$'\r'*|*\\*)
        die "refusing resource name with newline, carriage return or backslash in --resources: $1"
        ;;
    esac
  done < <(find "$1" -print0 2>/dev/null)
  bad="$(find "$1" -iname "preview.sha256" -print -quit 2>/dev/null)"
  [ -z "$bad" ] || die "--resources must not contain preview.sha256 (reserved manifest name): $bad"
}

xe() { printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g' -e 's/"/\&quot;/g'; }

hash_of() {
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk 'NR==1 {print $1}'
  elif command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk 'NR==1 {print $1}'
  else
    die "no SHA-256 tool available to hash: $1"
  fi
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

chk_manifest() {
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

verify_bundle() {
  raw="$1"
  app="$(chkpath "$1")"
  [ -d "$app" ] || die "bundle not found: $app"
  [ ! -L "$app" ] || die "bundle must not be a symlink: $app"
  case "$app" in
    *.app) ;;
    *) die "bundle path must end in .app: $app" ;;
  esac
  for d in Contents Contents/MacOS Contents/Resources; do
    [ -d "$app/$d" ] || die "missing bundle directory $d in: $app"
    [ ! -L "$app/$d" ] || die "bundle directory must not be a symlink: $d in: $app"
  done
  plist="$app/Contents/Info.plist"
  [ -f "$plist" ] || die "missing Contents/Info.plist in: $app"
  [ ! -L "$plist" ] || die "Info.plist must not be a symlink: $app"
  [ -s "$plist" ] || die "empty Contents/Info.plist in: $app"
  [ -z "$(find "$app" -type l -print -quit 2>/dev/null)" ] || die "bundle must not contain symlinks: $app"
  [ -z "$(find "$app" ! -type d ! -type f -print -quit 2>/dev/null)" ] || die "bundle must not contain non-regular entries: $app"
  while IFS= read -r -d '' entry; do
    case "$entry" in
      *$'\n'*|*$'\r'*|*\\*)
        die "bundle file name with newline, carriage return or backslash: $app"
        ;;
    esac
  done < <(find "$app" -print0 2>/dev/null)
  command -v plutil >/dev/null 2>&1 || command -v python3 >/dev/null 2>&1 || die "plutil or python3 is required to verify: $plist"
  lintp "$plist" || die "Info.plist does not parse: $plist"
  exe="$(plist_get "$plist" CFBundleExecutable)" || die "CFBundleExecutable unreadable in: $plist"
  gotid="$(plist_get "$plist" CFBundleIdentifier)" || die "CFBundleIdentifier unreadable in: $plist"
  chkident "$gotid"
  case "$exe" in
    ''|*/*|*\\*|.|..) die "invalid CFBundleExecutable '$exe' in: $plist" ;;
  esac
  namev="$(plist_get "$plist" CFBundleName)" || die "CFBundleName unreadable in: $plist"
  [ "$namev" = "$exe" ] || die "CFBundleName does not match CFBundleExecutable in: $plist"
  ptype="$(plist_get "$plist" CFBundlePackageType)" || die "CFBundlePackageType unreadable in: $plist"
  [ "$ptype" = "APPL" ] || die "CFBundlePackageType is not APPL in: $plist"
  sver="$(plist_get "$plist" CFBundleShortVersionString)" || die "CFBundleShortVersionString unreadable in: $plist"
  bver="$(plist_get "$plist" CFBundleVersion)" || die "CFBundleVersion unreadable in: $plist"
  chkver "$sver"
  chkver "$bver"
  [ "$sver" = "$bver" ] || die "bundle versions differ in: $plist"
  minosv="$(plist_get "$plist" LSMinimumSystemVersion)" || die "LSMinimumSystemVersion unreadable in: $plist"
  chkmin "$minosv"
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
  chk_manifest "$app" "$exe"
  printf 'OK %s %s %s arm64\n' "$raw" "$gotid" "$exe"
}

verify_staged() {
  sapp="$1"
  [ -d "$sapp" ] || die "staged bundle not found: $sapp"
  [ ! -L "$sapp" ] || die "staged bundle must not be a symlink: $sapp"
  if [ -n "$STAGE" ]; then
    [ ! -L "$STAGE" ] || die "staging directory must not be a symlink: $STAGE"
  fi
  chkparents "$OUT"
  [ ! -L "$BIN" ] && [ -f "$BIN" ] && [ -x "$BIN" ] && [ -s "$BIN" ] || die "--binary changed during packaging: $BIN"
  if [ -n "$ICON" ]; then
    [ ! -L "$ICON" ] && [ -f "$ICON" ] && [ -s "$ICON" ] || die "--icon changed during packaging: $ICON"
  fi
  verify_bundle "$sapp" required >/dev/null
  splist="$sapp/Contents/Info.plist"
  sid="$(plist_get "$splist" CFBundleIdentifier)" || die "staged CFBundleIdentifier unreadable: $sapp"
  [ "$sid" = "$IDENT" ] || die "staged bundle identifier mismatch: $sapp"
  sexec="$(plist_get "$splist" CFBundleExecutable)" || die "staged CFBundleExecutable unreadable: $sapp"
  [ "$sexec" = "$NAME" ] || die "staged bundle executable mismatch: $sapp"
  sver="$(plist_get "$splist" CFBundleShortVersionString)" || die "staged bundle version unreadable: $sapp"
  [ "$sver" = "$VER" ] || die "staged bundle version mismatch: $sapp"
  smin="$(plist_get "$splist" LSMinimumSystemVersion)" || die "staged bundle minimum OS unreadable: $sapp"
  [ "$smin" = "$MINOS" ] || die "staged bundle minimum OS mismatch: $sapp"
  if [ -n "$ICON" ]; then
    sicn="$(plist_get "$splist" CFBundleIconFile)" || die "staged bundle icon entry missing: $sapp"
    [ "$sicn" = "$NAME.icns" ] || die "staged bundle icon entry mismatch: $sapp"
    [ -n "$ICONSTAMP" ] || die "icon stamp missing during packaging: $sapp"
    [ "$(hash_of "$sapp/Contents/Resources/$NAME.icns")" = "$ICONSTAMP" ] || die "staged icon does not match --icon snapshot: $sapp"
  elif sicn="$(plist_get "$splist" CFBundleIconFile 2>/dev/null)"; then
    die "staged bundle has unexpected icon entry: $sapp"
  fi
  [ -n "$BINSTAMP" ] || die "binary stamp missing during packaging: $sapp"
  [ "$(hash_of "$sapp/Contents/MacOS/$NAME")" = "$BINSTAMP" ] || die "staged executable does not match --binary snapshot: $sapp"
  sres="$sapp/Contents/Resources"
  staged_files="$(cd "$sres" && find . -type f -print | LC_ALL=C sort | grep -Fvx './preview.sha256' || true)"
  if [ -n "$ICON" ]; then
    staged_files="$(printf '%s\n' "$staged_files" | grep -Fvx "./$NAME.icns" || true)"
  fi
  staged_dirs="$(cd "$sres" && find . -type d -print | LC_ALL=C sort)"
  if [ -n "$RES" ]; then
    [ ! -L "$RES" ] && [ -d "$RES" ] || die "--resources changed during packaging: $RES"
    [ -z "$(find "$RES" -type l -print -quit 2>/dev/null)" ] || die "--resources changed during packaging (symlink): $RES"
    [ -f "$STAGE/.reslist" ] && [ -f "$STAGE/.resdirs" ] || die "resources snapshot missing during packaging: $sapp"
    res_files="$(LC_ALL=C cut -c67- "$STAGE/.reslist")"
    res_dirs="$(cat "$STAGE/.resdirs")"
  else
    res_files=""
    res_dirs="."
  fi
  [ "$staged_files" = "$res_files" ] || die "staged resources do not match --resources snapshot: $sapp"
  [ "$staged_dirs" = "$res_dirs" ] || die "staged resource directories do not match --resources snapshot: $sapp"
  if [ -n "$RES" ]; then
    while IFS= read -r sline; do
      [ -n "$sline" ] || continue
      spath="${sline#*  }"
      [ "$(hash_of "$sres/$spath")" = "${sline%% *}" ] || die "staged resource does not match --resources snapshot: $spath"
    done < "$STAGE/.reslist"
  fi
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --binary)
      dup "$1"
      [ "$#" -ge 2 ] || die "--binary needs a value"
      val "$1" "$2"
      BIN="$2"
      shift 2
      ;;
    --output)
      dup "$1"
      [ "$#" -ge 2 ] || die "--output needs a value"
      val "$1" "$2"
      OUT="$2"
      shift 2
      ;;
    --verify)
      dup "$1"
      [ "$#" -ge 2 ] || die "--verify needs a value"
      val "$1" "$2"
      VERIFY="$2"
      shift 2
      ;;
    --name)
      dup "$1"
      [ "$#" -ge 2 ] || die "--name needs a value"
      val "$1" "$2"
      NAME="$2"
      shift 2
      ;;
    --identifier)
      dup "$1"
      [ "$#" -ge 2 ] || die "--identifier needs a value"
      val "$1" "$2"
      IDENT="$2"
      shift 2
      ;;
    --version)
      dup "$1"
      [ "$#" -ge 2 ] || die "--version needs a value"
      val "$1" "$2"
      VER="$2"
      shift 2
      ;;
    --min-os)
      dup "$1"
      [ "$#" -ge 2 ] || die "--min-os needs a value"
      val "$1" "$2"
      MINOS="$2"
      shift 2
      ;;
    --icon)
      dup "$1"
      [ "$#" -ge 2 ] || die "--icon needs a value"
      val "$1" "$2"
      ICON="$2"
      shift 2
      ;;
    --resources)
      dup "$1"
      [ "$#" -ge 2 ] || die "--resources needs a value"
      val "$1" "$2"
      RES="$2"
      shift 2
      ;;
    --replace)
      dup "$1"
      REPLACE=1
      shift
      ;;
    --dry-run)
      dup "$1"
      DRY=1
      shift
      ;;
    --build)
      dup "$1"
      BUILD=1
      shift
      ;;
    --target-dir)
      dup "$1"
      [ "$#" -ge 2 ] || die "--target-dir needs a value"
      val "$1" "$2"
      TDIR="$2"
      shift 2
      ;;
    *)
      die "unknown option: $1 (try --help)"
      ;;
  esac
done

case "$NAME" in
  *[!A-Za-z0-9._-]*|'') die "invalid --name (letters, digits, dot, underscore, hyphen only): $NAME" ;;
  .*) die "invalid --name (must not start with a dot): $NAME" ;;
esac
chkident "$IDENT"
case "$VER" in
  [0-9]*.[0-9]*.[0-9]*)
    case "$VER" in
      *[!0-9.]*|*..*|*.*.*.*|*.) die "invalid --version (expected X.Y.Z): $VER" ;;
    esac
    ;;
  *) die "invalid --version (expected X.Y.Z): $VER" ;;
esac
case "$MINOS" in
  [0-9]*.[0-9]*)
    case "$MINOS" in
      *[!0-9.]*|*..*|*.*.*.*|*.) die "invalid --min-os (expected X.Y): $MINOS" ;;
    esac
    ;;
  *) die "invalid --min-os (expected X.Y): $MINOS" ;;
esac

if [ -n "$VERIFY" ]; then
  [ -z "$BIN" ] && [ -z "$OUT" ] && [ "$DRY" = 0 ] && [ "$REPLACE" = 0 ] && [ "$BUILD" = 0 ] && [ -z "$TDIR" ] || die "--verify cannot combine with --binary, --output, --dry-run, --replace, --build or --target-dir"
  case " $SEEN " in
    *" --name "*|*" --identifier "*|*" --version "*|*" --min-os "*|*" --icon "*|*" --resources "*)
      die "--verify cannot combine with --name, --identifier, --version, --min-os, --icon or --resources"
      ;;
  esac
  verify_bundle "$VERIFY"
  exit 0
fi

if [ "$BUILD" = 1 ]; then
  [ -z "$BIN" ] || die "--build cannot combine with --binary"
  [ -n "$OUT" ] || die "--output is required (try --help)"
  ROOT="$(dirname "$(dirname "$(dirname "$(abspath "$0")")")")"
  [ -n "$TDIR" ] || TDIR="$ROOT/.scratch/dev/p01-p08/mac/package-target"
  TDIR="$(chkpath "$TDIR")"
  case "$TDIR" in
    */.scratch/*) ;;
    *) die "--target-dir must be under an ignored .scratch directory: $TDIR" ;;
  esac
  case "$TDIR" in
    "$ROOT/target"|"$ROOT/target"/*) die "--target-dir must not be the repo-root target directory: $TDIR" ;;
  esac
  OUTCHECK="$(chkpath "$OUT")"
  case "$OUTCHECK" in
    *.app) ;;
    *) die "--output must end in .app: $OUTCHECK" ;;
  esac
  case "$OUTCHECK" in
    "$TDIR"|"$TDIR"/*) die "--output must not be inside --target-dir: $OUTCHECK" ;;
  esac
  outparent="$(dirname "$OUTCHECK")"
  [ -d "$outparent" ] || die "--output parent directory does not exist: $outparent"
  [ ! -L "$outparent" ] || die "--output parent must not be a symlink: $outparent"
  if [ "$DRY" = 1 ]; then
    printf 'PLAN build=%s\n' "$TDIR/release/erpx-launcher"
    printf 'PLAN cargo_target_dir=%s\n' "$TDIR"
    printf 'PLAN cargo=cargo build -p erpx-launcher --release --no-default-features --features blitz\n'
    printf 'PLAN output=%s\n' "$OUTCHECK"
    printf 'PLAN name=%s identifier=%s version=%s min_os=%s\n' "$NAME" "$IDENT" "$VER" "$MINOS"
    [ -n "$ICON" ] && printf 'PLAN icon=%s\n' "$ICON"
    [ -n "$RES" ] && printf 'PLAN resources=%s\n' "$RES"
    printf 'PLAN unsigned preview; not installed; not signed\n'
    exit 0
  fi
  [ "$(uname -s)" = "Darwin" ] || die "--build requires macOS (no Apple target on this host; no build attempted)"
  command -v cargo >/dev/null 2>&1 || die "cargo is required for --build"
  [ -f "$ROOT/apps/launcher/Cargo.toml" ] || die "erpx-launcher crate not found under repo root: $ROOT"
  (cd "$ROOT" && CARGO_TARGET_DIR="$TDIR" cargo build -p erpx-launcher --release --no-default-features --features blitz) || die "erpx-launcher build failed"
  BIN="$TDIR/release/erpx-launcher"
  OUT="$OUTCHECK"
else
  [ -z "$TDIR" ] || die "--target-dir requires --build"
  [ -n "$BIN" ] || die "--binary is required (try --help)"
  [ -n "$OUT" ] || die "--output is required (try --help)"
fi

BIN="$(chkpath "$BIN")"
OUT="$(chkpath "$OUT")"
[ ! -L "$BIN" ] || die "--binary must not be a symlink: $BIN"
[ -f "$BIN" ] || die "--binary not found: $BIN"
[ -x "$BIN" ] || die "--binary is not executable: $BIN"
[ -s "$BIN" ] || die "--binary is empty: $BIN"

[ -n "$ICON" ] && ICON="$(chkpath "$ICON")"
if [ -n "$ICON" ]; then
  case "$ICON" in
    *.icns) ;;
    *) die "--icon must end in .icns: $ICON" ;;
  esac
  [ ! -L "$ICON" ] || die "--icon must not be a symlink: $ICON"
  [ -f "$ICON" ] || die "--icon not found: $ICON"
  [ -s "$ICON" ] || die "--icon is empty: $ICON"
fi

[ -n "$RES" ] && RES="$(chkpath "$RES")"
if [ -n "$RES" ]; then
  [ ! -L "$RES" ] || die "--resources must not be a symlink: $RES"
  [ -d "$RES" ] || die "--resources not found: $RES"
  [ -z "$(find "$RES" -type l -print -quit 2>/dev/null)" ] || die "--resources must not contain symlinks: $RES"
  scanres "$RES"
  chkparents "$RES"
fi

case "$OUT" in
  *.app) ;;
  *) die "--output must end in .app: $OUT" ;;
esac
case "$(basename "$OUT")" in
  ".$NAME.app"|"$NAME.app") ;;
  *) warn "--output basename differs from --name: $OUT" ;;
esac
parent="$(dirname "$OUT")"
[ -d "$parent" ] || die "--output parent directory does not exist: $parent"
[ ! -L "$parent" ] || die "--output parent must not be a symlink: $parent"
case "$parent" in
  "$BIN"|"$(dirname "$BIN")") die "--output parent must differ from the binary directory: $parent" ;;
esac
case "$OUT" in
  "$BIN"|"$BIN"/*) die "--output must not be inside the binary path: $OUT" ;;
esac
if [ -n "$RES" ]; then
  case "$OUT" in
    "$RES"|"$RES"/*) die "--output must not be inside --resources: $OUT" ;;
  esac
  case "$RES" in
    "$OUT"|"$OUT"/*) die "--resources must not be inside --output: $RES" ;;
  esac
  if [ -n "$ICON" ]; then
    if ci_has "$RES" "$NAME.icns"; then
      die "--resources already contains $NAME.icns; refusing overwrite by --icon: $RES"
    fi
  fi
fi
if [ -n "$ICON" ]; then
  case "$ICON" in
    "$OUT"|"$OUT"/*) die "--icon must not be inside --output: $ICON" ;;
  esac
fi
chkparents "$BIN"
[ -z "$ICON" ] || chkparents "$ICON"
chkparents "$OUT"

if [ -e "$OUT" ] || [ -L "$OUT" ]; then
  [ "$REPLACE" = 1 ] || die "output already exists (use --replace only for the same identifier): $OUT"
  [ -d "$OUT" ] && [ ! -L "$OUT" ] || die "--replace target must be a real directory: $OUT"
  oldid="$(plist_get "$OUT/Contents/Info.plist" CFBundleIdentifier 2>/dev/null || true)"
  [ "$oldid" = "$IDENT" ] || die "--replace refused: existing identifier '${oldid:-none}' != '$IDENT': $OUT"
fi

if [ "$DRY" = 1 ]; then
  printf 'PLAN binary=%s\n' "$BIN"
  printf 'PLAN output=%s\n' "$OUT"
  printf 'PLAN name=%s identifier=%s version=%s min_os=%s\n' "$NAME" "$IDENT" "$VER" "$MINOS"
  [ -n "$ICON" ] && printf 'PLAN icon=%s\n' "$ICON"
  [ -n "$RES" ] && printf 'PLAN resources=%s\n' "$RES"
  printf 'PLAN unsigned preview; not installed; not signed\n'
  exit 0
fi

[ "$(uname -s)" = "Darwin" ] || die "packaging requires macOS; use --dry-run elsewhere (no build attempted)"
fileout="$(file -b "$BIN" 2>/dev/null || true)"
case "$fileout" in
  *Mach-O*"shared library"*|*Mach-O*object*) die "--binary is not a Mach-O executable: $BIN" ;;
  *Mach-O*) ;;
  *) die "--binary is not a Mach-O executable: $BIN" ;;
esac
command -v shasum >/dev/null 2>&1 || die "shasum is required to write the preview checksum manifest"
command -v plutil >/dev/null 2>&1 || command -v python3 >/dev/null 2>&1 || die "plutil or python3 is required to validate Info.plist"

STAGE="$(mktemp -d "$parent/.erpx-pack.XXXXXX")" || die "cannot create staging directory in: $parent"
cleanup() {
  if [ -n "$STAGE" ] && [ ! -L "$STAGE" ]; then
    case "$STAGE" in
      "$parent"/.erpx-pack.*) rm -rf "$STAGE" ;;
    esac
  fi
}
rollback_catch() {
  trap - INT TERM
  if [ -n "$OLD" ] && [ -e "$OLD" ] && [ ! -e "$OUT" ]; then
    if mv "$OLD" "$OUT"; then
      OLD=""
    else
      warn "interrupted; previous bundle stranded at: $OLD"
    fi
  elif [ -n "$OLD" ] && [ -e "$OLD" ]; then
    warn "interrupted after publish; previous bundle copy retained at: $OLD"
  fi
  cleanup
  exit "$1"
}
trap cleanup EXIT
[ ! -L "$STAGE" ] || die "staging directory must not be a symlink: $STAGE"
STAGEAPP="$STAGE/$NAME.app"
mkdir -p "$STAGEAPP/Contents/MacOS" "$STAGEAPP/Contents/Resources"
chkparents "$OUT"
[ ! -L "$BIN" ] && [ -f "$BIN" ] && [ -x "$BIN" ] && [ -s "$BIN" ] || die "--binary changed during packaging: $BIN"
BINSTAMP="$(hash_of "$BIN")"
install -m 0755 "$BIN" "$STAGEAPP/Contents/MacOS/$NAME"

if [ -n "$RES" ]; then
  (cd "$RES" && find . -type d -print | LC_ALL=C sort > "$STAGE/.resdirs")
  (cd "$RES" && find . -type f -print | LC_ALL=C sort | while IFS= read -r rfile; do shasum -a 256 "$rfile"; done > "$STAGE/.reslist")
  cp -R "$RES/." "$STAGEAPP/Contents/Resources/"
fi
iconkey=""
if [ -n "$ICON" ]; then
  [ ! -L "$ICON" ] && [ -f "$ICON" ] && [ -s "$ICON" ] || die "--icon changed during packaging: $ICON"
  ICONSTAMP="$(hash_of "$ICON")"
  install -m 0644 "$ICON" "$STAGEAPP/Contents/Resources/$NAME.icns"
  iconkey="  <key>CFBundleIconFile</key>
  <string>$(xe "$NAME.icns")</string>
"
fi

cat > "$STAGEAPP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en_US</string>
$(printf '%s' "$iconkey")  <key>CFBundleDisplayName</key>
  <string>$(xe "$NAME")</string>
  <key>CFBundleExecutable</key>
  <string>$(xe "$NAME")</string>
  <key>CFBundleIdentifier</key>
  <string>$(xe "$IDENT")</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>$(xe "$NAME")</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$(xe "$VER")</string>
  <key>CFBundleVersion</key>
  <string>$(xe "$VER")</string>
  <key>LSMinimumSystemVersion</key>
  <string>$(xe "$MINOS")</string>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
</dict>
</plist>
EOF
chmod 0644 "$STAGEAPP/Contents/Info.plist"
lintp "$STAGEAPP/Contents/Info.plist" || die "generated Info.plist does not parse: $STAGEAPP/Contents/Info.plist"

(cd "$STAGEAPP" && find . -type f ! -path "./Contents/Resources/preview.sha256" -print | LC_ALL=C sort | while IFS= read -r mfile; do shasum -a 256 "$mfile"; done > "Contents/Resources/preview.sha256")
chmod 0644 "$STAGEAPP/Contents/Resources/preview.sha256"

verify_staged "$STAGEAPP" || die "staged verification failed before promotion: $STAGEAPP"

OLD=""
if [ -e "$OUT" ] || [ -L "$OUT" ]; then
  [ "$REPLACE" = 1 ] || die "output appeared during packaging; refusing to overwrite: $OUT"
  { [ -d "$OUT" ] && [ ! -L "$OUT" ]; } || die "--replace target must be a real directory: $OUT"
  oldid2="$(plist_get "$OUT/Contents/Info.plist" CFBundleIdentifier 2>/dev/null || true)"
  [ "$oldid2" = "$IDENT" ] || die "--replace refused at publish: existing identifier ${oldid2:-none} != $IDENT: $OUT"
fi
chkparents "$OUT"
[ ! -L "$STAGE" ] || die "staging directory must not be a symlink: $STAGE"
verify_staged "$STAGEAPP" || die "staged verification failed before promotion: $STAGEAPP"
trap 'rollback_catch 130' INT
trap 'rollback_catch 143' TERM
if [ -e "$OUT" ] || [ -L "$OUT" ]; then
  OLD="$(mktemp -d "$parent/.erpx-old.XXXXXX")" || die "cannot create backup staging in: $parent"
  rmdir "$OLD" || die "cannot prepare backup path in: $parent"
  mv "$OUT" "$OLD" || die "cannot move existing bundle aside: $OUT"
fi
if ! mv "$STAGEAPP" "$OUT"; then
  if [ -n "$OLD" ] && [ -e "$OLD" ] && [ ! -e "$OUT" ]; then
    if mv "$OLD" "$OUT"; then
      OLD=""
      die "cannot publish bundle; previous bundle restored: $OUT"
    fi
    die "cannot publish bundle; previous bundle stranded at: $OLD"
  fi
  die "cannot publish bundle: $OUT"
fi
if ! (trap - EXIT; verify_bundle "$OUT" required >/dev/null); then
  if [ -e "$OUT" ] && [ ! -L "$OUT" ]; then
    TRASH=""
    TRASH="$(mktemp -d "$parent/.erpx-trash.XXXXXX" 2>/dev/null || true)"
    if [ -n "$TRASH" ]; then
      rmdir "$TRASH" || TRASH=""
    fi
    if [ -n "$TRASH" ] && mv "$OUT" "$TRASH" 2>/dev/null; then
      case "$TRASH" in
        "$parent"/.erpx-trash.*)
          if [ ! -L "$TRASH" ]; then
            rm -rf "$TRASH" || warn "could not remove rejected bundle copy: $TRASH"
          else
            warn "rejected bundle copy is a symlink; left at: $TRASH"
          fi
          ;;
      esac
    else
      warn "post-publish verification failed; rejected bundle left at: $OUT"
    fi
  fi
  if [ -n "$OLD" ] && [ -e "$OLD" ]; then
    if [ ! -e "$OUT" ] && mv "$OLD" "$OUT"; then
      OLD=""
      die "post-publish verification failed; previous bundle restored: $OUT"
    fi
    die "post-publish verification failed; rejected bundle at: $OUT; previous bundle stranded at: $OLD"
  fi
  die "post-publish verification failed: $OUT"
fi
trap - INT TERM
trap - EXIT
cleanup || warn "published but could not remove staging directory: $STAGE"
if [ -n "$OLD" ]; then
  case "$OLD" in
    "$parent"/.erpx-old.*)
      if [ ! -L "$OLD" ]; then
        rm -rf "$OLD" || warn "published but could not remove previous bundle copy: $OLD"
      else
        warn "published but previous bundle copy is a symlink; left at: $OLD"
      fi
      ;;
    *) warn "published but previous bundle copy left at: $OLD" ;;
  esac
fi
printf "Created unsigned preview bundle: %s\n" "$OUT"
printf "Not installed, not signed, and not deployed. Run %s --verify %s to re-check.\n" "$0" "$OUT"
