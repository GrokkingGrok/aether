#!/bin/bash
# Install the app onto PATH, and optionally the GNOME Shell extension.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

app_only=0
for arg in "$@"; do
    case "$arg" in
        --app-only) app_only=1 ;;
        -h|--help)
            cat <<'EOF'
usage: scripts/install-local.sh [--app-only]

  --app-only  install ~/.local/bin/aether and skip the GNOME Shell extension
EOF
            exit 0
            ;;
        *)
            echo "unknown option: $arg" >&2
            exit 2
            ;;
    esac
done

cargo build --release -p aether
mkdir -p "$HOME/.local/bin"
install -m 755 "${CARGO_TARGET_DIR:-target}/release/aether" "$HOME/.local/bin/aether"

if [[ "$app_only" -eq 1 ]]; then
    echo "Installed ~/.local/bin/aether"
    echo "Try: aether --windowed"
    exit 0
fi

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
echo "Installed ~/.local/bin/aether and the extension."
echo "Enable it with: gnome-extensions enable ${uuid}"
echo "If the running Shell does not load it, log out and back in."
echo "Open the system menu and choose Aether."
