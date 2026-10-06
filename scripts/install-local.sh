#!/bin/bash
# Install the app onto PATH and the extension into the user Shell dir.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
cargo build --release -p aether
mkdir -p "$HOME/.local/bin"
install -m 755 "${CARGO_TARGET_DIR:-target}/release/aether" "$HOME/.local/bin/aether"

uuid=aether@grokkinggrok
dest="$HOME/.local/share/gnome-shell/extensions/$uuid"
rm -rf "$dest"
mkdir -p "$dest/schemas"
cp extension/metadata.json extension/extension.js extension/indicator.js \
    extension/process.js extension/displays.js extension/protocol.js \
    extension/prefs.js extension/COPYING "$dest/"
cp -a extension/icons "$dest/icons"
cp extension/schemas/*.xml "$dest/schemas/"
glib-compile-schemas "$dest/schemas"
echo "Installed. Log out and back in. Open it from the Aether row in the system menu."
