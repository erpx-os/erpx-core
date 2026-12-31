#!/bin/sh
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
ROOT=$(CDPATH= cd -- "$SCRIPT_DIR/../.." && pwd)
SECRETS="$ROOT/.scratch/dev/codex-resume/mac-services/secrets.env"
COMPOSE_FILE="$SCRIPT_DIR/mac-development.compose.yaml"
PROJECT="erpx-macdev"

unset DOCKER_HOST DOCKER_CONTEXT
CONTEXT=orbstack
SOCKET="unix://$HOME/.orbstack/run/docker.sock"
ENDPOINT=$(docker --context "$CONTEXT" context inspect -f '{{.Endpoints.docker.Host}}' "$CONTEXT" 2>/dev/null || true)
if [ "$ENDPOINT" != "$SOCKET" ]; then
  echo "refusing: docker context $CONTEXT endpoint is not $SOCKET" >&2
  exit 1
fi

if [ ! -f "$SECRETS" ]; then
  echo "refusing: private env file missing: $SECRETS" >&2
  echo "create it with mode 600 first; see ops/containers/mac-development.md" >&2
  exit 1
fi

case "${1:-}" in
  proof)
    exec python3 "$SCRIPT_DIR/mac-development-proof.py" --secrets "$SECRETS" --context "$CONTEXT"
    ;;
esac

case "${1:-}" in
  ps|down|logs|up|build)
    ;;
  *)
    echo "refusing: unsupported operation ${1:-<none>}; use ps, down, logs, up, build or proof" >&2
    exit 1
    ;;
esac

if [ "${1:-}" = "up" ] || [ "${1:-}" = "build" ]; then
  for ARG in "$@"; do
    case "$ARG" in
      --context|--context=*|--host|--host=*|--project-name|--project-name=*|--file|--file=*|--env-file|--env-file=*|--profile|--profile=*|--project-directory|--project-directory=*|-H*|-p*|-f*|-[!-]*[pfH]*)
        echo "refusing: $ARG would override the pinned context, project, file or env-file" >&2
        exit 1
        ;;
    esac
  done
fi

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

case "${1:-}" in
  ps|down)
    if [ "$#" != "1" ]; then
      echo "refusing: $1 takes no extra arguments; use exact container names on --context $CONTEXT" >&2
      exit 1
    fi
    ;;
esac

if [ "${1:-}" = "ps" ]; then
  PS_OUT=$(docker --context "$CONTEXT" ps -a --format '{{.Names}} {{.Status}} {{.Ports}}') || {
    echo "refusing: docker ps failed on $CONTEXT" >&2
    exit 1
  }
  printf '%s\n' "$PS_OUT" | grep -E '^(erpx-macdev-postgres-1|erpx-macdev-minio-1) ' || true
  exit 0
fi

if [ "${1:-}" = "down" ]; then
  for C in erpx-macdev-postgres-1 erpx-macdev-minio-1; do
    if docker --context "$CONTEXT" container inspect "$C" >/dev/null 2>&1; then
      docker --context "$CONTEXT" stop "$C" >/dev/null
    fi
  done
  exit 0
fi

if [ "${1:-}" = "logs" ]; then
  shift
  C=""
  FLAGS=""
  while [ "$#" -gt 0 ]; do
    A=$1
    shift
    case "$A" in
      postgres|minio)
        if [ -n "$C" ]; then
          echo "refusing: logs takes exactly one service" >&2
          exit 1
        fi
        if [ "$A" = "postgres" ]; then
          C=erpx-macdev-postgres-1
        else
          C=erpx-macdev-minio-1
        fi
        ;;
      -f|--follow|-t|--timestamps)
        FLAGS="$FLAGS $A"
        ;;
      --tail=*|--since=*|--until=*)
        VAL=${A#*=}
        if [ -z "$VAL" ]; then
          echo "refusing: $A needs a value" >&2
          exit 1
        fi
        FLAGS="$FLAGS $A"
        ;;
      --tail|--since|--until)
        if [ "$#" -lt 1 ]; then
          echo "refusing: $A needs a value" >&2
          exit 1
        fi
        case "$1" in
          -*)
            echo "refusing: $A value must not start with -" >&2
            exit 1
            ;;
        esac
        FLAGS="$FLAGS $A $1"
        shift
        ;;
      *)
        echo "refusing: unsupported logs argument $A" >&2
        exit 1
        ;;
    esac
  done
  if [ -z "$C" ]; then
    echo "refusing: logs service must be postgres or minio" >&2
    exit 1
  fi
  exec docker --context "$CONTEXT" logs $FLAGS "$C"
fi

if [ "${1:-}" = "up" ]; then
  for C in erpx-macdev-postgres-1 erpx-macdev-minio-1; do
    if docker --context "$CONTEXT" container inspect "$C" >/dev/null 2>&1; then
      echo "refusing: $C already exists on $CONTEXT; start it by exact name; refusing blind compose recreate" >&2
      exit 1
    fi
  done
fi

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
      OWNER=$(docker --context "$CONTEXT" ps --filter "publish=$PORT" --format "{{.Names}}" | grep -E '^(erpx-macdev-postgres-1|erpx-macdev-minio-1)$' | head -n 1 || true)
      if [ -z "$OWNER" ]; then
        echo "refusing: host port $PORT is already in use by another process" >&2
        exit 1
      fi
    fi
  done
fi

exec docker --context "$CONTEXT" compose --env-file "$SECRETS" -f "$COMPOSE_FILE" -p "$PROJECT" "$@"
