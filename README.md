# Aether

Fullscreen audio visualizer for GNOME Shell 50. Click the system status area, then the Aether row, to open it on the primary display. Escape closes it, and choosing that row again closes it too. The glyph in the top bar does not start it. A panel on the left chooses the display and the response, and it shows the six frequency bands from the default PipeWire output. S hides that panel. The same controls are in the extension settings.

The picture is either a quantum string or a nebula. The string is a lit ribbon that bends, splits, bridges, and throws waves with the sound. The nebula is a wormhole of filamentary gas. The mouth can leave the frame. It grows with the low end and thins when the highs rise. Mids move the folds. Glow is bloom on both. Particles scale the string. On the nebula they are a ceiling, and the music sets the rate and the speed. Some nebula particles are born on a complementary color and ease back toward the color the body had when they appeared. Color is a hue offset on the string and the speed of the nebula's color. Mirror and Seed change the nebula. The extension starts the `aether` program. That program is installed to `~/.local/bin` and is not part of the extension directory.

## Build

```
./scripts/fetch-sysroot.sh   # only when .sysroot is missing
npm install
./check.sh
./scripts/install-local.sh
```

`check.sh` runs rustfmt, pedantic clippy, the Rust tests, ESLint, the schema compile, and the gjs tests.

If the running Shell does not load a newly enabled extension, log out and back in. Open the system menu and choose Aether. Escape closes the view.
