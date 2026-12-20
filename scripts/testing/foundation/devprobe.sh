#!/bin/sh
set -u
usage() {
cat <<'EOF'
Usage: devprobe.sh [--context=NAME]
       devprobe.sh --help
Read-only host and daemon probe for the P03-DEV measurement protocol.
Prints host, git, Docker context, Colima, image, volume and editor facts.
Never starts, builds, pulls, prunes or edits anything. Missing tools,
contexts and images are reported as absent. Exit 2 on unknown arguments.
The extra context defaults to colima-erpx-foundation.
EOF
}
die() { printf 'error: %s\n' "$1" >&2; exit 2; }
have() { command -v "$1" >/dev/null 2>&1; }
ctx=colima-erpx-foundation
img=erpx-foundation-rust1.99.1:local
for arg in "$@"; do
case "$arg" in
--context=*) ctx=${arg#--context=} ;;
-h|--help|help) usage; exit 0 ;;
*) die "unknown argument: $arg" ;;
esac
done
printf 'measured_at_utc=%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || printf unknown)"
printf 'pwd=%s\n' "$PWD"
printf 'host=%s\n' "$(uname -srm 2>/dev/null || printf unknown)"
printf 'arch=%s\n' "$(uname -m 2>/dev/null || printf unknown)"
if have sw_vers; then
printf 'os=%s\n' "$(sw_vers -productVersion 2>/dev/null || printf unknown)"
else
printf 'os=absent\n'
fi
if git rev-parse --show-toplevel >/dev/null 2>&1; then
printf 'git_head=%s\n' "$(git rev-parse HEAD 2>/dev/null || printf unknown)"
printf 'git_branch=%s\n' "$(git branch --show-current 2>/dev/null || printf unknown)"
printf 'git_dirty_count=%s\n' "$(git status --porcelain --untracked-files=normal 2>/dev/null | wc -l | tr -d ' ')"
else
printf 'git_head=unknown\n'
fi
for c in docker docker-compose colima code wsl; do
if have "$c"; then printf 'tool_%s=%s\n' "$c" "$(command -v "$c")"; else printf 'tool_%s=absent\n' "$c"; fi
done
if [ -e /mnt/c ]; then printf 'mnt_c=present\n'; else printf 'mnt_c=absent\n'; fi
probe_ctx() {
name=$1
printf 'context=%s\n' "$name"
if ! have docker; then printf 'docker=absent\n'; return 0; fi
out=$(docker --context "$name" info --format 'ostype={{.OSType}} arch={{.Architecture}} server={{.ServerVersion}} driver={{.Driver}}' 2>/dev/null || true)
if [ -n "$out" ]; then printf '%s\n' "$out"; else printf 'info=absent\n'; fi
docker --context "$name" ps -a --format 'container={{.Names}} image={{.Image}} status={{.Status}}' 2>/dev/null || printf 'ps=absent\n'
docker --context "$name" image inspect "$img" --format 'image={{.Id}} arch={{.Architecture}} size={{.Size}} created={{.Created}} layers={{len .RootFS.Layers}}' 2>/dev/null || printf 'image_%s=absent\n' "$img"
docker --context "$name" images 'erpx-foundation*' --format 'tagged_image={{.Repository}}:{{.Tag}} {{.ID}} {{.Size}}' 2>/dev/null || true
docker --context "$name" system df 2>/dev/null || printf 'df=absent\n'
printf 'volumes_begin\n'
docker --context "$name" system df -v 2>/dev/null | sed -n '/Local Volumes space usage:/,/Build cache usage:/p' || true
printf 'volumes_end\n'
}
printf 'contexts_begin\n'
if have docker; then docker context ls 2>/dev/null || printf 'context_ls=failed\n'; else printf 'context_ls=absent\n'; fi
printf 'contexts_end\n'
if have colima; then colima list 2>/dev/null || printf 'colima_list=failed\n'; else printf 'colima_list=absent\n'; fi
cur=
if have docker; then cur=$(docker context show 2>/dev/null || printf unknown); fi
printf 'current_context=%s\n' "${cur:-absent}"
probe_ctx "${cur:-none}"
if [ "${cur:-}" != "$ctx" ]; then probe_ctx "$ctx"; fi
printf 'editor_begin\n'
if have code; then
code --list-extensions 2>/dev/null | grep -E 'remote-containers|vscode-containers' || printf 'code_dev_ext=absent\n'
else
printf 'code=absent\n'
fi
printf 'editor_end\n'
exit 0
