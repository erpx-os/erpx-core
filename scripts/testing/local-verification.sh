#!/bin/sh
# Run only inside a disposable source clone in the owned Linux verification container.
set -eu
umask 077
[ "$(uname -s)" = Linux ] && [ -f /.dockerenv ] || { echo ISOLATED_LINUX_CONTAINER_REQUIRED >&2; exit 2; }
[ "${GITHUB_ACTIONS:-}" != true ] || { echo LOCAL_RUN_MUST_NOT_IMPERSONATE_GITHUB >&2; exit 2; }
[ "$#" -eq 2 ] || { echo 'Usage: local-verification.sh <base-sha> <head-sha>' >&2; exit 2; }
base=$(git rev-parse --verify "$1^{commit}")
head=$(git rev-parse --verify "$2^{commit}")
[ "$(git rev-parse HEAD)" = "$head" ] && [ -z "$(git status --porcelain)" ] || { echo CLEAN_EXACT_CANDIDATE_REQUIRED >&2; exit 2; }
export CI=true ERPX_LOCAL_VERIFICATION=owned-linux-container
export ERPX_NODE_BIN=/usr/local/bin/node ERPX_BUN_BIN=/usr/local/bin/bun
[ -z "${ERPX_CI_CARGO_PROFILE:-}" ] || [ "$ERPX_CI_CARGO_PROFILE" = compact-v1 ] || { echo CI_CARGO_PROFILE_MISMATCH:ERPX_CI_CARGO_PROFILE >&2; exit 2; }
[ -z "${CARGO_INCREMENTAL:-}" ] || [ "$CARGO_INCREMENTAL" = 0 ] || { echo CI_CARGO_PROFILE_MISMATCH:CARGO_INCREMENTAL >&2; exit 2; }
[ -z "${CARGO_PROFILE_DEV_DEBUG:-}" ] || [ "$CARGO_PROFILE_DEV_DEBUG" = 0 ] || { echo CI_CARGO_PROFILE_MISMATCH:CARGO_PROFILE_DEV_DEBUG >&2; exit 2; }
[ -z "${CARGO_PROFILE_TEST_DEBUG:-}" ] || [ "$CARGO_PROFILE_TEST_DEBUG" = 0 ] || { echo CI_CARGO_PROFILE_MISMATCH:CARGO_PROFILE_TEST_DEBUG >&2; exit 2; }
[ -z "${CARGO_PROFILE_DEV_INCREMENTAL:-}" ] || [ "$CARGO_PROFILE_DEV_INCREMENTAL" = false ] || { echo CI_CARGO_PROFILE_MISMATCH:CARGO_PROFILE_DEV_INCREMENTAL >&2; exit 2; }
[ -z "${CARGO_PROFILE_TEST_INCREMENTAL:-}" ] || [ "$CARGO_PROFILE_TEST_INCREMENTAL" = false ] || { echo CI_CARGO_PROFILE_MISMATCH:CARGO_PROFILE_TEST_INCREMENTAL >&2; exit 2; }
[ -z "${SCCACHE_CACHE_SIZE:-}" ] || [ "$SCCACHE_CACHE_SIZE" = 10G ] || { echo CI_CARGO_PROFILE_MISMATCH:SCCACHE_CACHE_SIZE >&2; exit 2; }
export ERPX_CI_CARGO_PROFILE=compact-v1 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_INCREMENTAL=false CARGO_PROFILE_TEST_INCREMENTAL=false
case "${ERPX_VERIFICATION_LEASE:-}" in ''|*[!A-Za-z0-9._-]*) echo ERPX_VERIFICATION_LEASE_REQUIRED >&2; exit 2 ;; esac
[ -n "${ERPX_BUILD_PURPOSE:-}" ] || { echo ERPX_BUILD_PURPOSE_REQUIRED >&2; exit 2; }
[ -n "${ERPX_BUILD_ACCEPTANCE:-}" ] || { echo ERPX_BUILD_ACCEPTANCE_REQUIRED >&2; exit 2; }
free_kib=$(df -Pk . | awk 'NR==2 {print $4}')
case "$free_kib" in ''|*[!0-9]*) echo DISK_SPACE_UNAVAILABLE >&2; exit 2 ;; esac
[ "$free_kib" -ge 83886080 ] || { echo DISK_CRITICAL_FREE_SPACE_REQUIRED >&2; exit 2; }
[ "$free_kib" -ge 157286400 ] || echo "LOCAL_VERIFICATION_DISK_WARNING_FREE_GIB:$((free_kib / 1048576))" >&2
root_target=$(pwd)/target
case "${CARGO_TARGET_DIR:-}" in ''|"$root_target"|/cache/cargo-target) ;; *) echo CARGO_TARGET_DIR_MISMATCH >&2; exit 2 ;; esac
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root_target}"
case "${SCCACHE_DIR:-}" in ''|"$CARGO_TARGET_DIR/sccache"|/sccache) ;; *) echo SCCACHE_DIR_MISMATCH >&2; exit 2 ;; esac
export SCCACHE_DIR="${SCCACHE_DIR:-$CARGO_TARGET_DIR/sccache}" SCCACHE_CACHE_SIZE=10G
: "${ERPX_TEST_ADMIN_URL:?Owned disposable administrator required}"
: "${ERPX_CI_POSTGRES_MONITOR_URL:?Owned isolated PostgreSQL monitor required}"
: "${ERPX_CLAMAV_DATABASE_DIR:?Real scanner definitions required}"
: "${ERPX_CLAMAV_VERSION:?Observed scanner engine version required}"
case "${ERPX_CLAMAV_PROVIDER:-}" in
  clamd|clamscan) scanner="${ERPX_CLAMAV_PROVIDER:-}" ;;
  "")
    case "${ERPX_CLAMD_SOCKET:-}" in
      ?*) scanner=clamd ;;
      *) scanner=clamscan ;;
    esac
    ;;
  *) echo ERPX_CLAMAV_PROVIDER_INVALID >&2; exit 2 ;;
esac
case "$scanner" in
  clamscan)
    case "${ERPX_CLAMSCAN_BIN:-}" in
      /*) ;;
      *) echo ERPX_CLAMSCAN_BIN_ABSOLUTE_PATH_REQUIRED >&2; exit 2 ;;
    esac
    [ -x "$ERPX_CLAMSCAN_BIN" ] || { echo ERPX_CLAMSCAN_BIN_REQUIRED >&2; exit 2; }
    [ -f "$ERPX_CLAMAV_DATABASE_DIR/daily.cvd" ] || [ -f "$ERPX_CLAMAV_DATABASE_DIR/daily.cld" ] || { echo ERPX_CLAMAV_DEFINITIONS_REQUIRED >&2; exit 2; }
    ;;
  clamd)
    : "${ERPX_CLAMD_SOCKET:?Real scanner socket required}"
    ;;
esac
: "${ERPX_NATIVE_VIPS_PREFIX:?Private native prefix required}"
mkdir -p .scratch/dev/local-verification
directory=$(mktemp -d .scratch/dev/local-verification/attempt.XXXXXXXX)
printf '%s\n' incomplete > "$directory/result"
printf '%s\n' "$base" > "$directory/base-sha"
printf '%s\n' "$head" > "$directory/head-sha"
printf '%s\n' "$ERPX_VERIFICATION_LEASE" > "$directory/verification-lease"
printf '%s\n' "$ERPX_BUILD_PURPOSE" > "$directory/build-purpose"
printf '%s\n' "$ERPX_BUILD_ACCEPTANCE" > "$directory/build-acceptance"
printf '%s\n' "$free_kib" > "$directory/free-kib"
uname -sm > "$directory/platform"
run() {
  stage=$1; shift
  echo "LOCAL_VERIFICATION_STAGE:$stage"
  if "$@" > "$directory/$stage.log" 2>&1; then
    printf '%s\n' passed > "$directory/$stage.result"
  else
    code=$?
    printf 'failed:%s\n' "$code" > "$directory/$stage.result"
    echo "LOCAL_VERIFICATION_FAILED:$stage (private log retained)" >&2
    exit "$code"
  fi
}
run dependencies bun install --frozen-lockfile
run postgres-startup bun scripts/testing/ci-postgres-resource.ts --probe-only
run attachment-fixture bun scripts/testing/fixtures/generate-attachment-heic.ts --check
run attachments bun --conditions=react-server scripts/testing/ci-attachment-prerequisites.ts
run browser bunx playwright install chromium
run native-prefix bun scripts/testing/provision-native-worker.ts --prefix="$ERPX_NATIVE_VIPS_PREFIX"
export PKG_CONFIG_PATH="$ERPX_NATIVE_VIPS_PREFIX/lib/pkgconfig"
export ERPX_NATIVE_VIPS_LIBDIR="$ERPX_NATIVE_VIPS_PREFIX/lib"
CARGO_ENCODED_RUSTFLAGS=$(bun -e 'import {nativeWorkerLinkFlags} from "./scripts/testing/native-worker-link-flags"; process.stdout.write(nativeWorkerLinkFlags("linux",process.env.ERPX_NATIVE_VIPS_LIBDIR!))')
export CARGO_ENCODED_RUSTFLAGS
export ERPX_FILES_PREVIEW_BIN="$CARGO_TARGET_DIR/debug/erpx-render-preview"
run native-check bun scripts/testing/native-worker-toolchain.ts check
run native-clippy bun scripts/testing/native-worker-toolchain.ts clippy
run native-build bun scripts/testing/native-worker-toolchain.ts build
run native-link bun scripts/testing/native-worker-toolchain.ts inspect-linked
run affected bun scripts/testing/ci-postgres-resource.ts -- bun run test:ci --base="$base" --head="$head"
[ "$(git rev-parse HEAD)" = "$head" ] && [ -z "$(git status --porcelain)" ] || { echo CANDIDATE_CHANGED_DURING_VERIFICATION >&2; exit 2; }
printf '%s\n' 'All declared local stages passed; this is local evidence, not a hosted status or production acceptance.' > "$directory/result"
echo LOCAL_VERIFICATION_PASSED
