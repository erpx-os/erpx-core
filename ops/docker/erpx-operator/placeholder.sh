#!/bin/sh
set -eu
role=${1:-}
[ "$#" -eq 1 ] || { echo "Usage: $0 gateway|private-api|jobs" >&2; exit 2; }
case "$role" in
  gateway) listen=${ERPX_GATEWAY_LISTEN:-}; want=127.0.0.1:13300 ;;
  private-api) listen=${ERPX_PRIVATE_API_LISTEN:-}; want=127.0.0.1:13397 ;;
  jobs) listen=none; want=none ;;
  *) echo "Usage: $0 gateway|private-api|jobs" >&2; exit 2 ;;
esac
[ "$listen" = "$want" ] || { echo "ERPX_OPERATOR_PLACEHOLDER_REFUSED role=$role listen-invalid" >&2; exit 2; }
echo "ERPX_OPERATOR_PLACEHOLDER role=$role listen=$listen state=not-verified" >&2
exit 1
