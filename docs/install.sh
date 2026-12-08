#!/bin/bash
# Installs the latest Todizzy into /Applications and opens it.
# curl downloads don't get the quarantine flag, so macOS won't block the unsigned app.
set -euo pipefail

url="https://github.com/cullen-b/todizzy/releases/latest/download/Todizzy.zip"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

echo "Downloading Todizzy…"
curl -fsSL "$url" -o "$tmp/Todizzy.zip"
ditto -x -k "$tmp/Todizzy.zip" "$tmp"

dest="/Applications"
if [ ! -w "$dest" ]; then
  dest="$HOME/Applications"
  mkdir -p "$dest"
fi

osascript -e 'quit app id "com.todizzy.app"' >/dev/null 2>&1 || true
rm -rf "$dest/Todizzy.app"
mv "$tmp/Todizzy.app" "$dest/"
xattr -dr com.apple.quarantine "$dest/Todizzy.app" 2>/dev/null || true

open "$dest/Todizzy.app"
echo "Installed to $dest/Todizzy.app. Look for 🗒 in your menu bar."
