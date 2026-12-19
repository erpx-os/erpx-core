#!/bin/sh
set -eu
mode=${1:-dry-run}
arg=${2:-}
base="/Library/Application Support/ERPX-Staging"
quar_base="$base/.quarantine"
ld="/Library/LaunchDaemons"

usage() {
  printf '%s\n' "usage: retire-staging.sh [--dry-run|--apply|--restore QUARANTINE_DIR]" "default mode is dry-run; apply and restore require root"
}

sha_of() {
  shasum -a 256 "$1" | cut -d' ' -f1
}

size_of() {
  stat -f '%z' "$1"
}

is_disabled() {
  launchctl print-disabled system 2>/dev/null | grep -Fq "\"$1\" => disabled"
}

is_loaded() {
  launchctl print "system/$1" >/dev/null 2>&1
}

present() {
  if [ -e "$1" ]; then
    printf '%s present\n' "$1"
  else
    printf '%s MISSING\n' "$1"
    return 1
  fi
}

preserved() {
  ok=0
  for d in "$base/releases" "$base/backups" "$base/data" "$base/config" "$base/logs" "$base/runtime" "$base/current" "$base/ops"; do
    present "$d" || ok=1
  done
  return $ok
}

need_root() {
  if [ "$(id -u)" -ne 0 ]; then
    printf '%s\n' "error: root required" >&2
    printf 'operator command: sudo ops/macos/retire-staging.sh %s %s\n' "$mode" "$arg" >&2
    exit 1
  fi
}

dry() {
  ts=$(date -u +%Y%m%dT%H%M%SZ)
  quar="$quar_base/stage38-$ts"
  printf 'mode: dry-run (no changes)\nquarantine: %s\n' "$quar"
  for label in com.erpx.staging.web com.erpx.staging.jobs com.erpx.staging.backup; do
    p="$ld/$label.plist"
    loaded=no
    if is_loaded "$label"; then
      loaded=yes
    fi
    printf 'label: %s\nplist: %s\n' "$label" "$p"
    if [ -e "$p" ]; then
      printf 'exists: yes size: %s sha256: %s\n' "$(size_of "$p")" "$(sha_of "$p")"
    else
      printf 'exists: no\n'
    fi
    if is_disabled "$label"; then
      printf 'disabled: yes\n'
    else
      printf 'disabled: no\n'
    fi
    printf 'loaded: %s\n' "$loaded"
    printf 'plan: launchctl disable system/%s\n' "$label"
    if [ "$loaded" = yes ]; then
      printf 'plan: launchctl bootout system/%s\n' "$label"
    else
      printf 'plan: bootout skipped (not loaded)\n'
    fi
    printf 'plan: quarantine %s -> %s/%s.plist\n' "$p" "$quar" "$label"
  done
  printf 'preserved paths:\n'
  preserved || true
  printf 'dry-run complete: no changes made\n'
}

apply() {
  need_root
  preserved
  ts=$(date -u +%Y%m%dT%H%M%SZ)
  quar="$quar_base/stage38-$ts"
  if [ -e "$quar" ]; then
    printf 'error: quarantine exists: %s\n' "$quar" >&2
    exit 1
  fi
  mkdir -p "$quar_base"
  chmod 0700 "$quar_base"
  chown root:wheel "$quar_base"
  mkdir "$quar"
  chmod 0700 "$quar"
  chown root:wheel "$quar"
  printf 'quarantine: %s\n' "$quar"
  manifest="$quar/MANIFEST"
  : > "$manifest"
  chmod 0600 "$manifest"
  for label in com.erpx.staging.web com.erpx.staging.jobs com.erpx.staging.backup; do
    printf 'disable %s\n' "$label"
    launchctl disable "system/$label"
    if is_loaded "$label"; then
      printf 'bootout %s\n' "$label"
      launchctl bootout "system/$label"
    else
      printf 'bootout skipped (not loaded): %s\n' "$label"
    fi
  done
  for label in com.erpx.staging.web com.erpx.staging.jobs com.erpx.staging.backup; do
    p="$ld/$label.plist"
    q="$quar/$label.plist"
    if [ -e "$p" ]; then
      printf '%s\t%s\t%s\t%s\n' "$label" "$p" "$(sha_of "$p")" "$(size_of "$p")" >> "$manifest"
      mv "$p" "$q"
      chmod 0600 "$q"
      printf 'quarantined: %s -> %s\n' "$p" "$q"
    else
      printf '%s\t%s\t%s\t%s\n' "$label" "$p" "absent" "0" >> "$manifest"
      printf 'already absent: %s\n' "$p"
    fi
  done
  for label in com.erpx.staging.web com.erpx.staging.jobs com.erpx.staging.backup; do
    p="$ld/$label.plist"
    if [ -e "$p" ]; then
      printf 'error: plist still present: %s\n' "$p" >&2
      exit 1
    fi
    if is_loaded "$label"; then
      printf 'error: still loaded: %s\n' "$label" >&2
      exit 1
    fi
    if is_disabled "$label"; then
      printf 'verified disabled: %s\n' "$label"
    else
      printf 'error: not disabled: %s\n' "$label" >&2
      exit 1
    fi
  done
  printf 'quarantine: %s\n' "$quar"
  printf 'restore command: sudo ops/macos/retire-staging.sh --restore %s\n' "$quar"
  preserved
  printf 'apply complete: staging units disabled and quarantined; all data preserved\n'
}

restore() {
  need_root
  quar=$arg
  case "$quar" in
    "$quar_base"/*) ;;
    *)
      printf 'error: quarantine dir must be under %s\n' "$quar_base" >&2
      exit 1
      ;;
  esac
  if [ ! -d "$quar" ]; then
    printf 'error: quarantine dir missing: %s\n' "$quar" >&2
    exit 1
  fi
  for label in com.erpx.staging.web com.erpx.staging.jobs com.erpx.staging.backup; do
    p="$ld/$label.plist"
    q="$quar/$label.plist"
    if [ -e "$p" ]; then
      printf 'error: destination exists: %s\n' "$p" >&2
      exit 1
    fi
    if [ -e "$q" ]; then
      mv "$q" "$p"
      chown root:wheel "$p"
      chmod 0644 "$p"
      launchctl enable "system/$label"
      launchctl bootstrap system "$p"
      printf 'restored: %s\n' "$p"
    else
      printf 'quarantine missing, skipped: %s\n' "$q"
    fi
  done
  printf 'restore complete: %s\n' "$quar"
}

case "$mode" in
  dry-run|--dry-run) dry ;;
  apply|--apply) apply ;;
  restore|--restore) restore ;;
  -h|--help|help) usage ;;
  *)
    usage >&2
    exit 2
    ;;
esac
