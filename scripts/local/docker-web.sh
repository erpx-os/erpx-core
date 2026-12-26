#!/bin/sh
set -eu
dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$dir
while [ ! -f "$root/scripts/local/dev.ts" ]; do
  parent=$(dirname -- "$root")
  if [ "$parent" = "$root" ]; then
    echo "docker-web: FAIL workspace-root-not-found" >&2
    exit 1
  fi
  root=$parent
done
cd "$root"
PATH="/usr/local/bin:/usr/bin:/bin${PATH:+:$PATH}"
export PATH
exec bun --no-env-file "$dir/docker-web.ts" "$@"
