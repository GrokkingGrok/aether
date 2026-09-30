#!/bin/bash
# Phase gate: formatting, pedantic clippy, tests, extension lint, schema.
set -euo pipefail
cd "$(dirname "$0")"

# Dependency crates are not ours to restyle. Workspace lints still cover Aether.
cargo fmt --all --check
cargo clippy --workspace --all-targets --no-deps -- -D warnings
cargo test --workspace

if [[ ! -x node_modules/.bin/eslint ]]; then
    npm install
fi
node_modules/.bin/eslint extension tests

while IFS= read -r -d '' file; do
    node --check "$file"
done < <(find extension tests -name '*.js' -print0)

glib-compile-schemas --dry-run extension/schemas

gjs -m tests/protocol.js
gjs -m tests/displays.js
gjs -m tests/quit-reap.js

forbidden() {
    echo "forbidden import: $1" >&2
    exit 1
}

shell_files=(
    extension/extension.js
    extension/indicator.js
    extension/process.js
    extension/displays.js
    extension/protocol.js
)
if grep -E "gi://(Gdk|Gtk|Adw)|imports\\.gi\\.(Gdk|Gtk|Adw)" "${shell_files[@]}"; then
    forbidden "shell entry point imports Gdk, Gtk, or Adw"
fi
if grep -E "gi://(Clutter|Meta|St|Shell)|imports\\.gi\\.(Clutter|Meta|St|Shell)" extension/prefs.js; then
    forbidden "prefs.js imports Clutter, Meta, St, or Shell"
fi
