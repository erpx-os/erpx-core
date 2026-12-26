#!/bin/sh
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
ROOT=$(CDPATH= cd -- "$SCRIPT_DIR/../.." && pwd)
SECRETS="$ROOT/.scratch/dev/codex-resume/mac-services/secrets.env"
COMPOSE_FILE="$SCRIPT_DIR/mac-development.compose.yaml"
PROJECT="erpx-macdev"

if [ "$(docker context show)" != "colima-erpx-foundation" ]; then
  echo "refusing: docker context is not colima-erpx-foundation" >&2
  exit 1
fi

if [ ! -f "$SECRETS" ]; then
  echo "refusing: private env file missing: $SECRETS" >&2
  echo "create it with mode 600 first; see ops/containers/mac-development.md" >&2
  exit 1
fi

case "${1:-}" in
  proof)
    exec python3 "$SCRIPT_DIR/mac-development-proof.py" --secrets "$SECRETS"
    ;;
esac

IS_UP=0
NEED_SRC=0
for ARG in "$@"; do
  if [ "$ARG" = "up" ]; then
    IS_UP=1
    NEED_SRC=1
  fi
  if [ "$ARG" = "build" ]; then
    NEED_SRC=1
  fi
done

if [ "$NEED_SRC" = "1" ]; then
  SRC="$ROOT/.scratch/dev/codex-resume/mac-services/src-minio"
  if [ ! -f "$SRC/go.mod" ]; then
    echo "refusing: MinIO official source checkout missing: $SRC" >&2
    echo "clone the pinned release first; see ops/containers/mac-development.md" >&2
    exit 1
  fi
  cp "$SCRIPT_DIR/mac-development-minio.Dockerfile" "$SRC/Dockerfile.macdev"
fi

if [ "$IS_UP" = "1" ]; then
  for KEY in ERPX_MACDEV_PG_PORT ERPX_MACDEV_MINIO_PORT ERPX_MACDEV_MINIO_CONSOLE_PORT; do
    PORT=$(grep -E "^$KEY=" "$SECRETS" | cut -d= -f2-)
    if [ -z "$PORT" ]; then
      echo "refusing: $KEY is empty in the private env file" >&2
      exit 1
    fi
    if [ "$KEY" = "ERPX_MACDEV_PG_PORT" ]; then
      case "$PORT" in
        ''|*[!0-9]*)
          echo "refusing: $KEY must be a numeric port in the private env file" >&2
          exit 1
          ;;
      esac
      if [ "$PORT" -lt 49152 ] || [ "$PORT" -gt 65535 ]; then
        echo "refusing: $KEY must be in the ephemeral range 49152-65535 for Local API compatibility" >&2
        exit 1
      fi
    fi
    if lsof -nP -iTCP:"$PORT" -sTCP:LISTEN >/dev/null 2>&1; then
      OWNER=$(docker ps --filter "publish=$PORT" --format "{{.Names}}" | grep -E "^${PROJECT}-" | head -n 1 || true)
      if [ -z "$OWNER" ]; then
        echo "refusing: host port $PORT is already in use by another process" >&2
        exit 1
      fi
    fi
  done
fi

exec docker-compose --env-file "$SECRETS" -f "$COMPOSE_FILE" -p "$PROJECT" "$@"
