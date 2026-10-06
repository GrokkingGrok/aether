# Aether

Fullscreen music visualizer for GNOME Shell 50. The Aether row in the system
menu opens it on the display you last chose. Escape closes it. Choosing that
row again closes it too. The glyph in the top bar does not start it.

The picture is an endless kaleidoscope that zooms into itself and never
repeats. Ten octave bands from the default PipeWire output steer it. A panel
on the left shows those bands, how much the picture follows each one, and the
feel and look of the current effect. S hides that panel. Settings live in
`~/.config/aether/settings.toml` and are owned by the app. The GNOME extension
is a launcher only.

## The kaleidoscope

A folding fractal, mirrored into 3–12 wedges, drawn in HDR with bloom and an
AgX tone map. The zoom is seamless: one more fold is the same as one more
zoom level, so it never runs out of precision.

Hover a band pill to see what it does here:

| Band | Role |
| --- | --- |
| 30 Hz | Surge: pushes the zoom forward; hits lunge into it |
| 60 Hz | Pulse: kicks send shockwave rings out from the center |
| 119 Hz | Morph: the bass line reshapes the fractal |
| 238 Hz | Spin: turns the whole kaleidoscope |
| 475 Hz | Curl: twists the arms into spirals |
| 947 Hz | Color flow: moves the palette through the bands |
| 1.9 kHz | Facets: sharpens the folds from liquid to crystal |
| 3.8 kHz | Ripple: a fine shimmer that runs outward |
| 7.5 kHz | Sparkle: glints on the bright filaments |
| 15 kHz | Halo: glow and an iridescent sheen |

Feel is Punch, Smoothness, Speed, and Glow. Look is a palette (Aurora, Ember,
Opal, Abyss, Jewel, Solar) and a mirrors stepper from 3 to 12. Adding another
effect later is a new crate plus one line in the registry; the panel and
settings pick it up from there.

## Build

Needs Rust 1.99, `pipewire-devel`, and `clang-devel`.

```
npm install
./check.sh
./scripts/install-local.sh
```

`check.sh` runs rustfmt, pedantic clippy, the Rust tests, ESLint, the schema
compile, and the gjs tests. `install-local.sh` puts `aether` in `~/.local/bin`
and the extension in the user Shell directory.

If the running Shell does not load a newly enabled extension, log out and
back in. Open the system menu and choose Aether.

To try the app without the extension, from a terminal:

```
cargo run -p aether -- --windowed
```

or, fullscreen on the display saved in settings:

```
cargo run -p aether
```

## Preview

`aether-preview` renders the effect offline through the real GPU path, from a
WAV file or a built-in song that works every band:

```
cargo run --release -p aether-preview -- --seconds 32 --count 12 --sheet preview.png
```
