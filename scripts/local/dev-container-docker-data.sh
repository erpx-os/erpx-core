#!/bin/sh
set -eu
cmd=${1:-contract}
key=${ERPX_DEV_WORKSPACE_KEY:-}
ctx=${ERPX_DOCKER_CONTEXT:-colima-erpx-foundation}
image=${ERPX_DEV_CONTAINER_IMAGE:-erpx-opensource-dev-toolchain-files-lcms2191:local}
case "${ERPX_ENVIRONMENT:-local}" in
  local) ;;
  *) echo 'LOCAL_DEVELOPMENT_ONLY' >&2; exit 2 ;;
esac
case "$key" in
  ''|*[!a-z0-9-]*|-*|*-) echo 'Set ERPX_DEV_WORKSPACE_KEY to a unique lowercase checkout-and-architecture key.' >&2; exit 2 ;;
esac
case "$cmd" in
  contract|verify|provision-secrets|ensure-files-root|stage-operator|verify-operator) ;;
  *) echo 'Usage: dev-container-docker-data.sh contract|verify|provision-secrets|ensure-files-root|stage-operator|verify-operator' >&2; exit 2 ;;
esac
project="erpx-devdest-$key"
secrets_volume="${project}_secrets"
postgres_volume="${project}-postgres"
source_volume="${project}-source"
files_volume="${project}-native-files"
operator_project='erpx-3595247530-arm64-operator'
operator_postgres_volume="$operator_project-postgres-data"
operator_runtime_volume="$operator_project-runtime"
d() { docker --context "$ctx" "$@"; }
volume_present() { d volume inspect "$1" >/dev/null 2>&1; }
require_image() { d image inspect "$image" >/dev/null 2>&1 || { echo 'TOOLCHAIN_IMAGE_REQUIRED' >&2; exit 1; }; }
require_volume() { volume_present "$1" || { echo "VOLUME_MISSING:$1" >&2; exit 1; }; }
check_owner() {
  owner=$(d volume inspect --format '{{ index .Labels "com.docker.compose.project" }}' "$1" 2>/dev/null || true)
  case "$owner" in
    ''|'<no value>'|"$2") ;;
    *) echo 'WORKSPACE_VOLUME_OWNER_MISMATCH' >&2; exit 1 ;;
  esac
}
print_contract() {
  require_operator_key
  printf '%s\n' \
    'mode=local-development-only' \
    "docker_context=$ctx" \
    "secrets_volume=$secrets_volume:/run/erpx-secrets:ro" \
    'secret_files=/run/erpx-secrets/postgres,/run/erpx-secrets/test-admin,/run/erpx-secrets/test-admin-url,/run/erpx-secrets/workspace-key (mode 0600, non-empty)' \
    "postgres_volume=$postgres_volume (postgres service only; never mounted into workspace)" \
    "files_volume=$files_volume:/workspace/erpx-native-files (rw; mode 0700; uid:gid 65532:65532; non-symlink)" \
    'tmpfs=/run/erpx-native-files-tmp (mode 0700; uid:gid 65532:65532)' \
    'env_non_secret=ERPX_DEV_WORKSPACE_KEY,ERPX_DATA_DIR=/workspace/erpx/.runtime/local,ERPX_ENVIRONMENT=local,ERPX_DATABASE_MANIFEST=/workspace/erpx/.runtime/local/config/databases.json' \
    'env_existing_foundation=ERPX_FOUNDATION_KEY,SCCACHE_DIR=/sccache,CARGO_INCREMENTAL=0' \
    'postgres=127.0.0.1:5432 via devdest workspace network namespace (POSTGRES_PASSWORD_FILE=/run/erpx-secrets/postgres)' \
    'config_files=/workspace/erpx/.runtime/local/config/*.json (mode 0600, generated in-container)' \
    'published_ports=none (host gateway 3100 and private-api 3197 unchanged)' \
    "operator_project=$operator_project (fixed; ERPX_OPERATOR_KEY unset-or-exact)" \
    "operator_postgres_volume=$operator_postgres_volume (fresh-only; PG_VERSION refused)" \
    "operator_runtime_volume=$operator_runtime_volume:/workspace/erpx/.runtime/operator (fresh-only; non-empty refused)" \
    'operator_stage=stage-operator creates only absent operator volumes; never deletes,never overwrites; freshness probes mount read-only' \
    'operator_forbidden=leased devdest volumes as destination or source-overwrite target,populated destinations,tunnel or container changes' \
    'forbidden=no env file,no secret values in env or argv,no image layers,no staging,no production'
}
verify_volumes() {
  require_image
  require_volume "$secrets_volume"
  require_volume "$postgres_volume"
  require_volume "$files_volume"
  check_owner "$postgres_volume" "$project"
  check_owner "$files_volume" "$project"
  d run --rm --network=none -e ERPX_DEV_WORKSPACE_KEY="$key" \
    -v "$secrets_volume:/secrets:ro" -v "$files_volume:/files:ro" "$image" sh -ec '
      for f in postgres test-admin test-admin-url workspace-key; do
        test -s "/secrets/$f" || { echo "SECRET_FILE_MISSING:$f" >&2; exit 1; }
        test "$(stat -c %a "/secrets/$f")" = 600 || { echo "SECRET_FILE_MODE:$f" >&2; exit 1; }
        echo "ok secret $f present mode=600"
      done
      test "$(cat /secrets/workspace-key)" = "$ERPX_DEV_WORKSPACE_KEY" || { echo WORKSPACE_LEASE_MISMATCH >&2; exit 1; }
      echo "ok lease workspace-key"
      test -d /files && ! test -L /files || { echo NATIVE_FILES_DIRECTORY_INVALID >&2; exit 1; }
      test "$(stat -c %a /files)" = 700 || { echo NATIVE_FILES_MODE_INVALID >&2; exit 1; }
      test "$(stat -c %u:%g /files)" = 65532:65532 || { echo NATIVE_FILES_OWNER_INVALID >&2; exit 1; }
      echo "ok files root mode=700 owner=65532:65532"
    '
  echo 'verify=PASS'
}
generate_secrets() {
  d run --rm --network=none -e ERPX_DEV_WORKSPACE_KEY="$key" \
    -v "$secrets_volume:/secrets" "$image" sh -ec '
      umask 077
      if test -f /secrets/workspace-key; then
        test "$(cat /secrets/workspace-key)" = "$ERPX_DEV_WORKSPACE_KEY" || { echo WORKSPACE_LEASE_MISMATCH >&2; exit 1; }
      else
        printf "%s\n" "$ERPX_DEV_WORKSPACE_KEY" > /secrets/workspace-key
      fi
      test -s /secrets/postgres || openssl rand -hex 32 > /secrets/postgres
      test -s /secrets/test-admin || openssl rand -hex 32 > /secrets/test-admin
      chmod 600 /secrets/postgres /secrets/test-admin /secrets/workspace-key
      printf "postgresql://erpx_test_admin:%s@127.0.0.1:5432/postgres" "$(cat /secrets/test-admin)" > /secrets/test-admin-url
      chmod 600 /secrets/test-admin-url
    '
}
provision_secrets() {
  require_image
  if volume_present "$secrets_volume"; then
    generate_secrets
  else
    if volume_present "$postgres_volume" || volume_present "$files_volume" || volume_present "$source_volume"; then
      echo 'MISSING_LEASE_WITH_EXISTING_DATA' >&2; exit 1
    fi
    d volume create "$secrets_volume" >/dev/null
    generate_secrets
  fi
  echo 'secrets=provisioned-or-present (existing secret files unchanged; values not printed)'
}
ensure_files_root() {
  require_image
  require_volume "$secrets_volume"
  require_volume "$files_volume"
  check_owner "$files_volume" "$project"
  d run --rm --network=none -v "$files_volume:/files" "$image" sh -ec '
    test ! -L /files || { echo NATIVE_FILES_DIRECTORY_INVALID >&2; exit 1; }
    chown 65532:65532 /files
    chmod 700 /files
    test -d /files && test "$(stat -c %a /files)" = 700 && test "$(stat -c %u:%g /files)" = 65532:65532 || { echo NATIVE_FILES_DIRECTORY_INVALID >&2; exit 1; }
  '
  echo 'files_root=ensured mode=700 owner=65532:65532 (no files copied)'
}
require_operator_key() {
  [ -z "${ERPX_OPERATOR_KEY:-}" ] || [ "$ERPX_OPERATOR_KEY" = "$operator_project" ] || { echo 'OPERATOR_KEY_MISMATCH' >&2; exit 2; }
}
refuse_devdest() {
  case "$1" in
    *devdest*) echo "LEASED_DEVDEST_VOLUME_FORBIDDEN:$1" >&2; exit 1 ;;
  esac
}
tunnel_running() {
  for c in erpx-local-tunnel erpx-local-proxy; do
    running=$(d inspect --format '{{.State.Running}}' "$c" 2>/dev/null || echo missing)
    [ "$running" = true ] || { echo "TUNNEL_NOT_RUNNING:$c" >&2; exit 1; }
  done
}
postgres_fresh() {
  volume_present "$1" || return 0
  d run --rm --network=none -v "$1:/mnt:ro" "$image" sh -ec 'if find /mnt -name PG_VERSION -print -quit 2>/dev/null | grep -q .; then exit 1; fi' || { echo "OPERATOR_POSTGRES_POPULATED:$1" >&2; exit 1; }
}
runtime_fresh() {
  volume_present "$1" || return 0
  d run --rm --network=none -v "$1:/mnt:ro" "$image" sh -ec 'if find /mnt -mindepth 1 -print -quit 2>/dev/null | grep -q .; then exit 1; fi' || { echo "OPERATOR_RUNTIME_POPULATED:$1" >&2; exit 1; }
}
stage_operator() {
  require_image
  require_operator_key
  tunnel_running
  refuse_devdest "$operator_postgres_volume"
  refuse_devdest "$operator_runtime_volume"
  if volume_present "$operator_postgres_volume"; then
    check_owner "$operator_postgres_volume" "$operator_project"
    postgres_fresh "$operator_postgres_volume"
  else
    d volume create "$operator_postgres_volume" >/dev/null
  fi
  if volume_present "$operator_runtime_volume"; then
    check_owner "$operator_runtime_volume" "$operator_project"
    runtime_fresh "$operator_runtime_volume"
  else
    d volume create "$operator_runtime_volume" >/dev/null
  fi
  echo "operator=staged-fresh postgres=$operator_postgres_volume runtime=$operator_runtime_volume tunnel=preserved deleted=none"
}
verify_operator() {
  require_image
  require_operator_key
  tunnel_running
  refuse_devdest "$operator_postgres_volume"
  refuse_devdest "$operator_runtime_volume"
  if volume_present "$operator_postgres_volume"; then
    check_owner "$operator_postgres_volume" "$operator_project"
    postgres_fresh "$operator_postgres_volume"
    echo "ok operator postgres fresh $operator_postgres_volume"
  else
    echo "ok operator postgres absent-fresh $operator_postgres_volume"
  fi
  if volume_present "$operator_runtime_volume"; then
    check_owner "$operator_runtime_volume" "$operator_project"
    runtime_fresh "$operator_runtime_volume"
    echo "ok operator runtime fresh $operator_runtime_volume"
  else
    echo "ok operator runtime absent-fresh $operator_runtime_volume"
  fi
  echo 'tunnel=preserved deleted=none verify-operator=PASS'
}
case "$cmd" in
  contract) print_contract ;;
  verify) verify_volumes ;;
  provision-secrets) provision_secrets ;;
  ensure-files-root) ensure_files_root ;;
  stage-operator) stage_operator ;;
  verify-operator) verify_operator ;;
esac
