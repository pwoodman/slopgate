#!/bin/sh
set -eu
dry=0
uninstall=0
host=""
while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) dry=1 ;;
    --uninstall) uninstall=1 ;;
    --host) host="${2:-}"; shift ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
dest="${HOME}/.local/bin/slopgate"
source="${root}/target/release/slopgate"
if [ "$uninstall" -eq 1 ]; then
  echo "uninstall: remove ${dest}"
  if [ "$dry" -eq 0 ] && [ -f "$dest" ]; then
    if [ -n "$host" ]; then "$dest" install-hook --host "$host" --uninstall; fi
    rm -f "$dest"
  fi
  exit 0
fi
echo "install: copy ${source} -> ${dest}"
if [ ! -f "$source" ]; then
  echo "Release binary is missing. Run: cargo build --release --locked" >&2
  exit 1
fi
if [ "$dry" -eq 0 ]; then
  mkdir -p "$(dirname "$dest")"
  stage=$(mktemp "$dest.pending.XXXXXX")
  trap 'rm -f "$stage"' EXIT
  cp "$source" "$stage"
  chmod 755 "$stage"
  cmp "$stage" "$source"
  if [ -f "$dest" ]; then
    backup=$(mktemp "$dest.previous.XXXXXX")
    cp -p "$dest" "$backup"
    echo "Preserved $backup"
  fi
  mv -f "$stage" "$dest"
fi
if [ -n "$host" ]; then
  echo "hook: slopgate install-hook --host ${host}"
  if [ "$dry" -eq 0 ]; then
    "$dest" install-hook --host "$host"
  fi
fi
