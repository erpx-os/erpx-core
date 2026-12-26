#!/bin/sh
set -eu
usage() {
cat <<'EOF'
Usage: measure-cache.sh <label|sizes|snapshot> [options]
       measure-cache.sh --help

Modes (explicit opt-in; no mode prints this help and exits 0):
  label       Print reproducibility label only: UTC time, pwd, host,
              arch, git HEAD/branch/dirty count, tool versions,
              SCCACHE_DIR and CARGO_TARGET_DIR.
  sizes       Print label, then byte and human sizes for target,
              cargo registry, cargo git and sccache dirs.
  snapshot    Print label and sizes, then sccache --show-stats
              when sccache is present.

Options (each takes =PATH; env ERPX_MEASURE_* sets the same defaults):
  --target=PATH     Build output dir (default: $CARGO_TARGET_DIR or ./target)
  --registry=PATH   Cargo registry dir (default: $CARGO_HOME/registry,
                    else $HOME/.cargo/registry, else /usr/local/cargo/registry)
  --git-cache=PATH  Cargo git dir (default: $CARGO_HOME/git,
                    else $HOME/.cargo/git, else /usr/local/cargo/git)
  --sccache=PATH    sccache dir (default: $SCCACHE_DIR or /sccache)

Env overrides: ERPX_MEASURE_TARGET, ERPX_MEASURE_REGISTRY,
ERPX_MEASURE_GIT, ERPX_MEASURE_SCCACHE.

Guarantees: this script never builds, downloads, prunes, removes
volumes, edits files, or calls docker. Missing dirs and tools are
reported as absent. Exit 2 on unknown or repeated arguments.

Examples:
  sh .devcontainer/foundation/measure-cache.sh snapshot
  sh .devcontainer/foundation/measure-cache.sh sizes --target=/tmp/probe/target
EOF
}
die() {
printf 'error: %s\n' "$1" >&2
exit 2
}
have() {
command -v "$1" >/dev/null 2>&1
}
ver() {
if have "$1"; then
"$@" 2>/dev/null | sed -n '1p'
else
printf 'absent\n'
fi
}
label() {
printf 'measured_at_utc=%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || printf unknown)"
printf 'pwd=%s\n' "$PWD"
printf 'host=%s\n' "$(uname -srm 2>/dev/null || printf unknown)"
printf 'arch=%s\n' "$(uname -m 2>/dev/null || printf unknown)"
if have dpkg; then
printf 'dpkg_arch=%s\n' "$(dpkg --print-architecture 2>/dev/null || printf unknown)"
else
printf 'dpkg_arch=absent\n'
fi
if git rev-parse --show-toplevel >/dev/null 2>&1; then
printf 'git_head=%s\n' "$(git rev-parse HEAD 2>/dev/null || printf unknown)"
printf 'git_branch=%s\n' "$(git branch --show-current 2>/dev/null || printf unknown)"
printf 'git_dirty_count=%s\n' "$(git status --porcelain --untracked-files=normal 2>/dev/null | wc -l | tr -d ' ')"
else
printf 'git_head=unknown\n'
printf 'git_branch=unknown\n'
printf 'git_dirty_count=unknown\n'
fi
printf 'rustc=%s\n' "$(ver rustc --version)"
printf 'cargo=%s\n' "$(ver cargo --version)"
printf 'cargo_clippy=%s\n' "$(ver cargo clippy --version)"
printf 'sccache=%s\n' "$(ver sccache --version)"
printf 'rustfmt=%s\n' "$(ver rustfmt --version)"
printf 'dx=%s\n' "$(ver dx --version)"
printf 'sccache_dir=%s\n' "${SCCACHE_DIR:-unset}"
printf 'cargo_target_dir=%s\n' "${CARGO_TARGET_DIR:-unset}"
}
size_one() {
name=$1
path=$2
printf '%s_path=%s\n' "$name" "$path"
if [ ! -e "$path" ]; then
printf '%s_bytes=absent\n' "$name"
printf '%s_human=absent\n' "$name"
return 0
fi
bytes=$(du -sb "$path" 2>/dev/null | cut -f1 || true)
if [ -z "$bytes" ]; then
kb=$(du -sk "$path" 2>/dev/null | cut -f1 || true)
case "$kb" in
''|*[!0-9]*) bytes=unknown ;;
*) bytes=$((kb * 1024)) ;;
esac
fi
printf '%s_bytes=%s\n' "$name" "$bytes"
printf '%s_human=%s\n' "$name" "$(du -sh "$path" 2>/dev/null | cut -f1 || printf unknown)"
}
sizes() {
size_one target "$def_tgt"
size_one registry "$def_reg"
size_one git_cache "$def_git"
size_one sccache "$def_scc"
}
stats() {
printf 'sccache_show_stats_begin\n'
if have sccache; then
sccache --show-stats 2>/dev/null || printf 'sccache_show_stats=failed\n'
else
printf 'sccache_show_stats=absent\n'
fi
printf 'sccache_show_stats_end\n'
}
mode=
for arg in "$@"; do
case "$arg" in
label|sizes|snapshot)
if [ -n "$mode" ]; then
die "multiple modes: $mode and $arg"
fi
mode=$arg
;;
-h|--help|help)
usage
exit 0
;;
--target=*)
def_tgt=${arg#--target=}
;;
--registry=*)
def_reg=${arg#--registry=}
;;
--git-cache=*)
def_git=${arg#--git-cache=}
;;
--sccache=*)
def_scc=${arg#--sccache=}
;;
*)
die "unknown argument: $arg"
;;
esac
done
if [ -z "$mode" ]; then
usage
exit 0
fi
: "${def_tgt:=${ERPX_MEASURE_TARGET:-${CARGO_TARGET_DIR:-target}}}"
if [ -n "${CARGO_HOME:-}" ]; then
home_def=$CARGO_HOME
elif [ -n "${HOME:-}" ]; then
home_def=$HOME/.cargo
else
home_def=/usr/local/cargo
fi
: "${def_reg:=${ERPX_MEASURE_REGISTRY:-$home_def/registry}}"
: "${def_git:=${ERPX_MEASURE_GIT:-$home_def/git}}"
: "${def_scc:=${ERPX_MEASURE_SCCACHE:-${SCCACHE_DIR:-/sccache}}}"
case "$mode" in
label)
label
;;
sizes)
label
sizes
;;
snapshot)
label
sizes
stats
;;
esac
