#!/bin/bash
# Kept so older links keep working. Runs the installer that each release ships:
#
#   curl --proto '=https' --tlsv1.2 -LsSf https://github.com/casoon/auditmysite/releases/latest/download/auditmysite-installer.sh | sh
#
# That installer checks the SHA-256 and installs into ~/.local/bin. This wrapper keeps the
# old behaviour on top: an existing auditmysite on PATH is replaced in place, so an old copy
# never shadows the new one, and INSTALL_DIR picks the directory.
# AUDITMYSITE_VERSION pins a release, e.g. v2.5.0 (default: latest).
set -euo pipefail

version="${AUDITMYSITE_VERSION:-latest}"
if [ "$version" = "latest" ]; then
  url="https://github.com/casoon/auditmysite/releases/latest/download/auditmysite-installer.sh"
else
  url="https://github.com/casoon/auditmysite/releases/download/v${version#v}/auditmysite-installer.sh"
fi

dir="${INSTALL_DIR:-}"
if [ -z "$dir" ]; then
  existing=$(command -v auditmysite 2>/dev/null || true)
  [ -n "$existing" ] && dir=$(dirname "$existing")
fi
if [ -n "$dir" ]; then
  mkdir -p "$dir"
  export AUDITMYSITE_UNMANAGED_INSTALL="$dir"
fi

curl --proto '=https' --tlsv1.2 -LsSf "$url" | sh

if ! command -v google-chrome >/dev/null 2>&1 && ! command -v chromium >/dev/null 2>&1 &&
  [ ! -f "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" ]; then
  echo
  echo "auditmysite needs Chrome or Chromium. 'auditmysite browser install' fetches a managed"
  echo "Chrome for Testing; 'auditmysite browser detect' lists what it finds."
fi
