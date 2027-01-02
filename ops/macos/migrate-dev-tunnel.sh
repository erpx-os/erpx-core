#!/bin/sh
set -eu
CTX=colima-erpx-foundation
LABEL=com.erpx.tunnel
PLIST=/Library/LaunchDaemons/com.erpx.tunnel.plist
CONFIRM_NAME=ERPX_DEV_TUNNEL_CUTOVER_CONFIRM
CONFIRM_VALUE=move-erpx-local-dev-connector-to-docker
MODE=check
TOKEN_ARG=
COMPOSE_ARG=
OPERATOR=
OPERATOR_HOME=
ROOT_DIR=
PROJ_DIR=
COMPOSE_FILE=
PROJECT=
TOKEN_FILE=
TOKEN_DIR=
TOKEN_USER=
DOCKER_BIN=
COMPOSE_BIN=
KIND=
REPLICA_UP=0
BOOTED=0

usage() {
  printf '%s\n' 'usage: ops/macos/migrate-dev-tunnel.sh [--check|--validate-replica|--execute|--rollback] [--token-file=PATH] [--compose-file=PATH]'
  printf '%s\n' 'default --check reads state, renders the Docker project, and changes nothing'
  printf '%s\n' '--validate-replica needs no sudo without root: up, wait healthy, verify dev health, then down; the host connector is never touched'
  printf '%s\n' 'with sudo it can also stat the existing host token file and run Docker as the operator'
  printf '%s\n' 'check example: ops/macos/migrate-dev-tunnel.sh --check --token-file="$HOME/.config/erpx-development/erpx-local-secrets/erpx-local.token"'
  printf '%s\n' 'validate example: sudo ops/macos/migrate-dev-tunnel.sh --validate-replica --token-file="$HOME/.config/erpx-development/erpx-local-secrets/erpx-local.token"'
  printf '%s\n' 'execute example: sudo env ERPX_DEV_TUNNEL_CUTOVER_CONFIRM=move-erpx-local-dev-connector-to-docker ops/macos/migrate-dev-tunnel.sh --execute --token-file=PATH'
  printf '%s\n' 'rollback example: sudo ops/macos/migrate-dev-tunnel.sh --rollback --token-file=PATH'
  printf '%s\n' 'token PATH is a file path only and is never a secret value; the file must be regular, outside the repository, mode 0600, named erpx-local.token'
  printf '%s\n' 'candidate order: --token-file, environment file variable, then the dedicated operator file'
  printf '%s\n' 'dedicated directory if needed (operator-run, never by this script): install -d -m 0700 "$HOME/.config/erpx-development/erpx-local-secrets" && install -m 0600 <existing-token-file> "$HOME/.config/erpx-development/erpx-local-secrets/erpx-local.token"'
  printf '%s\n' 'the mounted directory must contain only erpx-local.token; this script guards that before any start and derives TOKEN_DIR and TOKEN_USER from the validated file'
  printf '%s\n' 'this script never reads, copies, prints, or passes a token value; it only stats paths and bind-mounts the dedicated directory read-only through Compose'
  printf '%s\n' 'execute starts the Docker replica first, requires healthy plus dev health, and only then runs launchctl bootout system/com.erpx.tunnel'
  printf '%s\n' 'any execute failure after bootout bootstraps the host connector again and removes the Docker replica'
  printf '%s\n' 'staging hostnames and erpx-internal.jesadakorn.com are refused in the Docker project files; staging services are never loaded by this script'
  printf '%s\n' 'gateway 3100 and private-api 3197 are only health-checked; this script never starts or stops them; ports 3000, 3001, and 8080 are unused'
}

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

need_root() {
  if [ "$(id -u)" -ne 0 ]; then
    die 'root required; run this mode through sudo from the operator account'
  fi
  if [ -z "${SUDO_USER:-}" ]; then
    die 'SUDO_USER is empty; run through sudo from the operator account so Docker can run as that operator'
  fi
}

is_loaded() {
  launchctl print "system/$1" >/dev/null 2>&1
}

code_of() {
  _c=$(curl -s -o /dev/null -w '%{http_code}' --max-time 10 "$1" 2>/dev/null || true)
  if [ -z "$_c" ]; then
    _c=000
  fi
  printf '%s' "$_c"
}

code_of_host() {
  _c=$(curl -s -o /dev/null -w '%{http_code}' --max-time 10 -H "Host: $1" "$2" 2>/dev/null || true)
  if [ -z "$_c" ]; then
    _c=000
  fi
  printf '%s' "$_c"
}

expect_code() {
  _got=$(code_of "$2")
  if [ "$_got" = "$3" ]; then
    printf 'OK %s %s\n' "$1" "$_got"
    return 0
  fi
  printf 'FAIL %s expected=%s got=%s\n' "$1" "$3" "$_got" >&2
  return 1
}

locals_ok() {
  expect_code 'local-gateway-3100' 'http://127.0.0.1:3100/api/health' 200 || return 1
  expect_code 'local-private-api-3197' 'http://127.0.0.1:3197/api/health' 200 || return 1
  _g=$(code_of_host 'erpx-internal.jesadakorn.com' 'http://127.0.0.1:3100/api/health')
  if [ "$_g" = 404 ]; then
    printf '%s\n' 'OK local-erpx-internal-tombstone 404'
    return 0
  fi
  printf 'FAIL local-erpx-internal-tombstone expected=404 got=%s\n' "$_g" >&2
  return 1
}

pub_one() {
  _g=$(code_of "https://$1/api/health")
  if [ "$_g" = 200 ]; then
    if [ "${2:-}" != q ]; then
      printf 'OK public:%s 200\n' "$1"
    fi
    return 0
  fi
  if [ "${2:-}" != q ]; then
    printf 'FAIL public:%s expected=200 got=%s\n' "$1" "$_g" >&2
  fi
  return 1
}

pub_ok() {
  for _h in acme.jesadakorn.com northstar.jesadakorn.com admin.jesadakorn.com account-dev-erpx.jesadakorn.com console-dev-erpx.jesadakorn.com; do
    pub_one "$_h" "${1:-}" || return 1
  done
  _g=$(code_of 'https://erpx-internal.jesadakorn.com/api/health')
  if [ "$_g" != 404 ]; then
    if [ "${1:-}" != q ]; then
      printf 'FAIL public:erpx-internal expected=404 got=%s\n' "$_g" >&2
    fi
    return 1
  fi
  if [ "${1:-}" != q ]; then
    printf '%s\n' 'OK public:erpx-internal-retired 404'
  fi
  return 0
}

pub_wait() {
  _n=0
  while [ "$_n" -lt 12 ]; do
    if pub_ok q; then
      return 0
    fi
    sleep 5
    _n=$((_n + 1))
  done
  return 1
}

resolve_operator() {
  if [ "$(id -u)" -eq 0 ]; then
    need_root
    OPERATOR=$SUDO_USER
  else
    OPERATOR=$(id -un)
    OPERATOR_HOME=$HOME
  fi
  if [ -z "$OPERATOR" ] || [ "$OPERATOR" = root ] || [ "$OPERATOR" = nobody ]; then
    die 'operator account is not usable for Docker commands'
  fi
  if ! id "$OPERATOR" >/dev/null 2>&1; then
    die "operator account not found: $OPERATOR"
  fi
  if [ "$(id -u)" -eq 0 ]; then
    OPERATOR_HOME=$(dscl . -read "/Users/$OPERATOR" NFSHomeDirectory 2>/dev/null | sed 's/^NFSHomeDirectory:[[:space:]]*//')
    if [ -z "$OPERATOR_HOME" ]; then
      OPERATOR_HOME=/Users/$OPERATOR
    fi
  fi
  if [ -z "$OPERATOR_HOME" ] || [ ! -d "$OPERATOR_HOME" ]; then
    die 'operator home directory could not be resolved'
  fi
}

resolve_root() {
  ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
  if [ ! -f "$ROOT_DIR/Cargo.toml" ]; then
    die 'repository root could not be resolved from the script path'
  fi
}

resolve_compose() {
  if [ -n "$COMPOSE_ARG" ]; then
    COMPOSE_FILE=$COMPOSE_ARG
  elif [ -f "$ROOT_DIR/ops/cloudflare/erpx-local/compose.yaml" ]; then
    COMPOSE_FILE=$ROOT_DIR/ops/cloudflare/erpx-local/compose.yaml
  elif [ -f "$ROOT_DIR/ops/cloudflare/erpx-development/compose.yaml" ]; then
    COMPOSE_FILE=$ROOT_DIR/ops/cloudflare/erpx-development/compose.yaml
  else
    die 'no Docker tunnel project found; expected ops/cloudflare/erpx-local/compose.yaml or ops/cloudflare/erpx-development/compose.yaml'
  fi
  case "$COMPOSE_FILE" in
    /*) ;;
    *) COMPOSE_FILE=$ROOT_DIR/$COMPOSE_FILE ;;
  esac
  if [ ! -f "$COMPOSE_FILE" ]; then
    die "compose file not found: $COMPOSE_FILE"
  fi
  PROJ_DIR=$(dirname -- "$COMPOSE_FILE")
  PROJECT=$(sed -n 's/^name:[[:space:]]*\([A-Za-z0-9_-][A-Za-z0-9_-]*\)[[:space:]]*$/\1/p' "$COMPOSE_FILE" | head -n 1)
  if [ -z "$PROJECT" ]; then
    die 'compose project name is missing'
  fi
  case "$PROJECT" in
    *[!a-z0-9_-]*)
      die "compose project name is not a safe lowercase name: $PROJECT"
      ;;
  esac
}

check_forbidden() {
  for _f in "$COMPOSE_FILE" "$PROJ_DIR"/nginx.conf "$PROJ_DIR"/config.yml "$PROJ_DIR"/config.yaml "$PROJ_DIR"/config.example.yml "$PROJ_DIR"/config.example.yaml; do
    if [ -f "$_f" ]; then
      if grep -Eq '(^|[^A-Za-z0-9-])(erpx|console-erpx|erpx-internal)\.jesadakorn\.com([^A-Za-z0-9-]|$)' "$_f"; then
        die "forbidden staging or retired hostname found in $_f"
      fi
    fi
  done
  printf '%s\n' 'OK no staging or erpx-internal hostname in Docker project files'
}

check_staging_state() {
  _loaded=no
  for _l in com.erpx.staging.web com.erpx.staging.jobs com.erpx.staging.backup; do
    if is_loaded "$_l"; then
      _loaded=yes
      printf 'staging label loaded: %s\n' "$_l"
    fi
  done
  _listen=no
  if command -v lsof >/dev/null 2>&1; then
    if lsof -nP -iTCP:3103 -sTCP:LISTEN >/dev/null 2>&1; then
      _listen=yes
    fi
  fi
  printf 'staging loaded=%s listener3103=%s\n' "$_loaded" "$_listen"
  if [ "$MODE" = execute ]; then
    if [ "$_loaded" = yes ]; then
      die 'staging services are still loaded; retire staging first and re-run; this script never loads staging'
    fi
    if [ "$_listen" = yes ]; then
      die 'port 3103 is listening; retire staging first and re-run; this script never starts staging'
    fi
  fi
}

token_guidance() {
  printf '%s\n' 'token file candidates: --token-file, environment file variable, dedicated operator file' >&2
  printf '%s\n' 'the dedicated directory must contain only erpx-local.token (directory mode 0700, file mode 0600, owned by the operator)' >&2
  printf '%s\n' 'create it manually: install -d -m 0700 "$HOME/.config/erpx-development/erpx-local-secrets" && install -m 0600 <existing-token-file> "$HOME/.config/erpx-development/erpx-local-secrets/erpx-local.token"' >&2
  printf '%s\n' 'this script never reads or copies any token file; it only stats paths and derives the directory and uid:gid from the validated file' >&2
}

validate_token_file() {
  _f=$1
  case "$_f" in
    /*) ;;
    *)
      printf 'error: token file path must be absolute: %s\n' "$_f" >&2
      return 1
      ;;
  esac
  case "$_f" in
    "$ROOT_DIR"/*)
      printf 'error: token file must be outside the repository: %s\n' "$_f" >&2
      return 1
      ;;
  esac
  if [ -L "$_f" ]; then
    printf 'error: token file must not be a symlink: %s\n' "$_f" >&2
    return 1
  fi
  if [ ! -f "$_f" ]; then
    printf 'error: token file is not a regular file readable by the current user: %s\n' "$_f" >&2
    return 1
  fi
  _m=$(stat -f '%Lp' "$_f" 2>/dev/null || true)
  _o=$(stat -f '%Su' "$_f" 2>/dev/null || true)
  _z=$(stat -f '%z' "$_f" 2>/dev/null || true)
  if [ -z "$_m" ] || [ -z "$_o" ] || [ -z "$_z" ]; then
    printf 'error: token file could not be statted: %s\n' "$_f" >&2
    return 1
  fi
  if [ "$_m" != 600 ]; then
    printf 'error: token file mode must be 600, got %s: %s\n' "$_m" "$_f" >&2
    return 1
  fi
  if [ "$_o" != "$OPERATOR" ]; then
    printf 'error: token file owner must be the operator, got %s: %s\n' "$_o" "$_f" >&2
    return 1
  fi
  case "$_z" in
    ''|*[!0-9]*)
      printf 'error: token file size is invalid: %s\n' "$_f" >&2
      return 1
      ;;
  esac
  if [ "$_z" -lt 1 ] || [ "$_z" -gt 4096 ]; then
    printf 'error: token file size must be between 1 and 4096 bytes: %s\n' "$_f" >&2
    return 1
  fi
  printf 'token file: %s mode=%s owner=%s size=%s\n' "$_f" "$_m" "$_o" "$_z"
  return 0
}

validate_token_dir() {
  _f=$1
  _d=$(dirname -- "$_f")
  case "$_f" in
    "$_d"/erpx-local.token) ;;
    *)
      printf 'error: token file must be named erpx-local.token in its dedicated directory: %s\n' "$_f" >&2
      return 1
      ;;
  esac
  if [ -L "$_d" ]; then
    printf 'error: dedicated token directory must not be a symlink: %s\n' "$_d" >&2
    return 1
  fi
  if [ ! -d "$_d" ]; then
    printf 'error: dedicated token directory is not a directory: %s\n' "$_d" >&2
    return 1
  fi
  _m=$(stat -f '%Lp' "$_d" 2>/dev/null || true)
  _o=$(stat -f '%Su' "$_d" 2>/dev/null || true)
  if [ -z "$_m" ] || [ -z "$_o" ]; then
    printf 'error: dedicated token directory could not be statted: %s\n' "$_d" >&2
    return 1
  fi
  if [ "$_m" != 700 ]; then
    printf 'error: dedicated token directory mode must be 700, got %s: %s\n' "$_m" "$_d" >&2
    return 1
  fi
  if [ "$_o" != "$OPERATOR" ]; then
    printf 'error: dedicated token directory owner must be the operator, got %s: %s\n' "$_o" "$_d" >&2
    return 1
  fi
  _only=$(find "$_d" -mindepth 1 -maxdepth 1 2>/dev/null || true)
  if [ "$_only" != "$_d/erpx-local.token" ]; then
    printf 'error: dedicated token directory must contain only erpx-local.token: %s\n' "$_d" >&2
    return 1
  fi
  printf 'token directory: %s mode=%s owner=%s entries=1\n' "$_d" "$_m" "$_o"
  return 0
}

try_token() {
  if validate_token_file "$1" && validate_token_dir "$1"; then
    TOKEN_FILE=$1
    TOKEN_DIR=$(dirname -- "$1")
    TOKEN_USER=$(id -u "$OPERATOR"):$(id -g "$OPERATOR")
    return 0
  fi
  return 1
}

resolve_token() {
  _strict=$1
  TOKEN_FILE=
  TOKEN_DIR=
  TOKEN_USER=
  _explicit=
  if [ -n "$TOKEN_ARG" ]; then
    _explicit=$TOKEN_ARG
  elif [ -n "${ERPX_LOCAL_TUNNEL_TOKEN_FILE:-}" ]; then
    _explicit=$ERPX_LOCAL_TUNNEL_TOKEN_FILE
  elif [ -n "${ERPX_DEVELOPMENT_TUNNEL_TOKEN_FILE:-}" ]; then
    _explicit=$ERPX_DEVELOPMENT_TUNNEL_TOKEN_FILE
  fi
  if [ -n "$_explicit" ]; then
    if try_token "$_explicit"; then
      return 0
    fi
    if [ "$_strict" = yes ]; then
      token_guidance
      die 'the explicitly supplied token file is invalid; no fallback token file was used'
    fi
    printf '%s\n' 'WARN: explicit token file is invalid; Docker removal will be reported as a manual step' >&2
    return 0
  fi
  if try_token "$OPERATOR_HOME/.config/erpx-development/erpx-local-secrets/erpx-local.token"; then
    return 0
  fi
  if [ "$_strict" = yes ]; then
    token_guidance
    die 'no valid token file found; no Docker replica was started and the host connector was not touched'
  fi
  printf '%s\n' 'WARN: no valid token file resolved; Docker commands will be reported as manual steps' >&2
  return 0
}

find_bin() {
  for _b in "$@"; do
    if [ -n "$_b" ] && [ -x "$_b" ]; then
      printf '%s' "$_b"
      return 0
    fi
  done
  return 1
}

as_operator() {
  if [ "$(id -u)" -eq 0 ]; then
    sudo -u "$OPERATOR" env HOME="$OPERATOR_HOME" PATH="$OPERATOR_HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin" "$@"
  else
    env HOME="$OPERATOR_HOME" DOCKER_CONTEXT="$CTX" "$@"
  fi
}

resolve_bins() {
  DOCKER_BIN=$(find_bin "$(command -v docker 2>/dev/null || true)" /opt/homebrew/bin/docker /usr/local/bin/docker /usr/bin/docker || true)
  COMPOSE_BIN=$(find_bin "$(command -v docker-compose 2>/dev/null || true)" /opt/homebrew/bin/docker-compose /usr/local/bin/docker-compose || true)
  if [ -z "$DOCKER_BIN" ]; then
    die 'docker CLI not found'
  fi
  KIND=
  if as_operator "$DOCKER_BIN" --context "$CTX" info >/dev/null 2>&1; then
    if as_operator "$DOCKER_BIN" --context "$CTX" compose version >/dev/null 2>&1; then
      KIND=plugin
    fi
  else
    die "Docker context $CTX is not reachable for operator $OPERATOR"
  fi
  if [ -z "$KIND" ]; then
    if [ -n "$COMPOSE_BIN" ]; then
      if as_operator env DOCKER_CONTEXT="$CTX" "$COMPOSE_BIN" version >/dev/null 2>&1; then
        KIND=standalone
      fi
    fi
  fi
  if [ -z "$KIND" ]; then
    die 'neither the Compose plugin nor standalone docker-compose is usable for the tunnel project'
  fi
  printf 'docker: %s\ncompose kind: %s\n' "$DOCKER_BIN" "$KIND"
}

dc() {
  if [ "$KIND" = plugin ]; then
    as_operator env DOCKER_CONTEXT="$CTX" ERPX_LOCAL_TUNNEL_TOKEN_FILE="$TOKEN_FILE" ERPX_DEVELOPMENT_TUNNEL_TOKEN_FILE="$TOKEN_FILE" ERPX_LOCAL_TUNNEL_TOKEN_DIR="$TOKEN_DIR" ERPX_LOCAL_TUNNEL_USER="$TOKEN_USER" "$DOCKER_BIN" --context "$CTX" compose -p "$PROJECT" -f "$COMPOSE_FILE" "$@"
  else
    as_operator env DOCKER_CONTEXT="$CTX" ERPX_LOCAL_TUNNEL_TOKEN_FILE="$TOKEN_FILE" ERPX_DEVELOPMENT_TUNNEL_TOKEN_FILE="$TOKEN_FILE" ERPX_LOCAL_TUNNEL_TOKEN_DIR="$TOKEN_DIR" ERPX_LOCAL_TUNNEL_USER="$TOKEN_USER" "$COMPOSE_BIN" -p "$PROJECT" -f "$COMPOSE_FILE" "$@"
  fi
}

preflight() {
  resolve_operator
  resolve_root
  resolve_compose
  if [ ! -f "$PLIST" ]; then
    die "host tunnel plist not found: $PLIST"
  fi
  _label=$(/usr/libexec/PlistBuddy -c 'Print :Label' "$PLIST" 2>/dev/null || true)
  if [ "$_label" != "$LABEL" ]; then
    die "host tunnel plist label mismatch: $_label"
  fi
  printf 'mode: %s\nproject: %s\ncompose file: %s\nplist: %s\n' "$MODE" "$PROJECT" "$COMPOSE_FILE" "$PLIST"
  if is_loaded "$LABEL"; then
    printf '%s\n' 'host connector: loaded'
  else
    printf '%s\n' 'host connector: not loaded'
  fi
  check_forbidden
  check_staging_state
  resolve_bins
}

render_check() {
  dc config --quiet || die 'Compose render failed; no container was started'
  _svcs=$(dc config --services 2>/dev/null || true)
  if ! printf '%s\n' "$_svcs" | grep -qx tunnel; then
    die 'Compose project has no tunnel service'
  fi
  printf '%s\n' 'OK compose renders and defines the tunnel service'
}

wait_healthy() {
  _cid=$(dc ps -q tunnel 2>/dev/null || true)
  if [ -z "$_cid" ]; then
    printf '%s\n' 'error: tunnel container id is empty' >&2
    return 1
  fi
  _n=0
  while [ "$_n" -lt 24 ]; do
    _st=$(as_operator "$DOCKER_BIN" --context "$CTX" inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}' "$_cid" 2>/dev/null || true)
    if [ "$_st" = healthy ]; then
      printf '%s\n' 'OK tunnel container healthy'
      return 0
    fi
    sleep 5
    _n=$((_n + 1))
  done
  printf '%s\n' 'error: tunnel container did not become healthy within 120 seconds' >&2
  printf '%s\n' 'inspect bounded logs as the operator; token values are never printed by this script' >&2
  return 1
}

restore_host() {
  if is_loaded "$LABEL"; then
    printf '%s\n' 'host connector already loaded'
    return 0
  fi
  if [ ! -f "$PLIST" ]; then
    printf '%s\n' 'error: plist missing; host connector cannot be restored automatically' >&2
    return 1
  fi
  printf '%s\n' 'restoring host connector via bootstrap'
  launchctl bootstrap system "$PLIST" || return 1
  _n=0
  while [ "$_n" -lt 12 ]; do
    if is_loaded "$LABEL"; then
      printf '%s\n' 'host connector restored'
      return 0
    fi
    sleep 5
    _n=$((_n + 1))
  done
  printf '%s\n' 'error: host connector did not load within 60 seconds' >&2
  return 1
}

cleanup() {
  _rc=$?
  if [ "$_rc" -ne 0 ]; then
    if [ "$BOOTED" = 1 ]; then
      printf '%s\n' 'failure after bootout; restoring the host connector' >&2
      restore_host || true
    fi
    if [ "$REPLICA_UP" = 1 ]; then
      printf '%s\n' 'failure with replica owned by this run; removing the replica' >&2
      dc down || true
    fi
  fi
  exit "$_rc"
}

parse_args() {
  while [ $# -gt 0 ]; do
    case "$1" in
      --check)
        MODE=check
        ;;
      --validate-replica)
        MODE=validate
        ;;
      --execute)
        MODE=execute
        ;;
      --rollback)
        MODE=rollback
        ;;
      --token-file=*)
        TOKEN_ARG=${1#--token-file=}
        ;;
      --token-file)
        if [ $# -lt 2 ]; then
          usage >&2
          exit 2
        fi
        TOKEN_ARG=$2
        shift
        ;;
      --compose-file=*)
        COMPOSE_ARG=${1#--compose-file=}
        ;;
      --compose-file)
        if [ $# -lt 2 ]; then
          usage >&2
          exit 2
        fi
        COMPOSE_ARG=$2
        shift
        ;;
      -h|--help|help)
        usage
        exit 0
        ;;
      *)
        usage >&2
        exit 2
        ;;
    esac
    shift
  done
}

parse_args "$@"
trap cleanup EXIT INT TERM

case "$MODE" in
  check)
    preflight
    resolve_token yes
    render_check
    locals_ok || die 'local preserved-service health failed'
    pub_ok || die 'public development health failed'
    printf '%s\n' 'check complete: ready for --validate-replica or --execute; nothing was changed'
    ;;
  validate)
    preflight
    if ! is_loaded "$LABEL"; then
      die 'host connector is not loaded, so the migration already happened; refusing to down the live Docker replica in validate mode'
    fi
    resolve_token yes
    render_check
    locals_ok || die 'local preserved-service health failed before replica validation'
    REPLICA_UP=1
    dc up -d tunnel || die 'Docker replica failed to start; host connector untouched'
    wait_healthy || die 'Docker replica validation failed; replica is being removed and the host connector was not touched'
    locals_ok || die 'local preserved-service health failed with replica up'
    pub_ok || die 'public development health failed with replica up'
    dc down || die 'Docker replica validation passed but replica removal failed'
    REPLICA_UP=0
    printf '%s\n' 'validate complete: replica proven healthy and removed; host connector untouched'
    ;;
  execute)
    need_root
    _confirm=${ERPX_DEV_TUNNEL_CUTOVER_CONFIRM:-}
    if [ "$_confirm" != "$CONFIRM_VALUE" ]; then
      die "confirmation environment variable $CONFIRM_NAME must equal $CONFIRM_VALUE"
    fi
    preflight
    resolve_token yes
    render_check
    locals_ok || die 'local preserved-service health failed before cutover'
    if ! is_loaded "$LABEL"; then
      _cid=$(dc ps -q tunnel 2>/dev/null || true)
      if [ -n "$_cid" ]; then
        _st=$(as_operator "$DOCKER_BIN" --context "$CTX" inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}' "$_cid" 2>/dev/null || true)
        if [ "$_st" = healthy ]; then
          pub_ok || die 'public development health failed in already-migrated state'
          printf '%s\n' 'execute complete: already migrated; host connector absent and Docker replica healthy; nothing was changed'
          exit 0
        fi
      fi
      die 'host connector is not loaded and no healthy Docker replica exists'
    fi
    REPLICA_UP=1
    dc up -d tunnel || die 'Docker replica failed to start; host connector untouched'
    wait_healthy || die 'Docker replica did not become healthy; host connector untouched'
    locals_ok || die 'local preserved-service health failed with replica up; host connector untouched'
    pub_ok || die 'public development health failed with replica up; host connector untouched'
    printf '%s\n' 'validated Docker replica and dev health recorded; booting out the host connector now'
    launchctl bootout "system/$LABEL" || die 'host bootout failed; replica is being removed'
    BOOTED=1
    if is_loaded "$LABEL"; then
      die 'host connector is still loaded after bootout'
    fi
    locals_ok || die 'local preserved-service health failed after bootout'
    pub_wait || die 'public development health failed after bootout'
    pub_ok || die 'public development health failed after bootout'
    REPLICA_UP=0
    BOOTED=0
    printf '%s\n' 'execute complete: Docker replica is the only erpx-local connector; host plist remains for reversible bootstrap'
    printf '%s\n' 'rollback command: sudo ops/macos/migrate-dev-tunnel.sh --rollback'
    ;;
  rollback)
    need_root
    preflight
    resolve_token no
    if ! is_loaded "$LABEL"; then
      restore_host || die 'host connector restore failed'
    else
      printf '%s\n' 'host connector already loaded'
    fi
    locals_ok || die 'local preserved-service health failed during rollback'
    pub_wait || die 'public development health failed during rollback'
    if [ -n "$TOKEN_FILE" ]; then
      dc down || die 'host connector restored but Docker replica removal failed'
      REPLICA_UP=0
    elif [ "$KIND" = plugin ]; then
      printf 'manual replica removal required: DOCKER_CONTEXT=%s ERPX_LOCAL_TUNNEL_TOKEN_FILE=<dedicated-dir>/erpx-local.token ERPX_LOCAL_TUNNEL_TOKEN_DIR=<dedicated-dir> ERPX_LOCAL_TUNNEL_USER=<operator-uid:gid> %s --context %s compose -p %s -f %s down\n' "$CTX" "$DOCKER_BIN" "$CTX" "$PROJECT" "$COMPOSE_FILE" >&2
    else
      printf 'manual replica removal required: DOCKER_CONTEXT=%s ERPX_LOCAL_TUNNEL_TOKEN_FILE=<dedicated-dir>/erpx-local.token ERPX_LOCAL_TUNNEL_TOKEN_DIR=<dedicated-dir> ERPX_LOCAL_TUNNEL_USER=<operator-uid:gid> %s -p %s -f %s down\n' "$CTX" "$COMPOSE_BIN" "$PROJECT" "$COMPOSE_FILE" >&2
    fi
    printf '%s\n' 'rollback complete: host connector restored; staging was never loaded by this script'
    ;;
esac
