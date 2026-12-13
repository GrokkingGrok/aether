# Aether

Fullscreen music visualizer for GNOME Shell 50. The Aether row in the system
menu opens it on the display you last chose. Escape closes it. Choosing that
row again closes it too. The glyph in the top bar does not start it.

Choose Kaleidoscope (the default), Orbifold or Dodeca in the Effect menu.
Ten octave bands from the default PipeWire output steer the picture. A panel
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

## Orbifold

Orbifold maps the Hopf base S²/A₅ of the Poincaré homology sphere S³/I*
onto a luminous globe. The far hemisphere continues outside the rim.
Klein's icosahedral forms put cyan fivefold vortices at the vertices,
violet threefold vortices at the face centers, and gold twofold vortices at
the edge midpoints. The shader draws one sector and reuses it by rotation,
so all 60 copies preserve the direction of the spirals.

Bass expands the shell, lights the field and bends the contours. Mids roll
the globe, spin the perpendicular E/B waves and move the fiber phase.
Highs sharpen the threads and light their crossings. The colors show
phase and interference, not a physical energy-density measurement.

Under Look, **Zoom** (0.6–1.8) sets the sphere's size and **Harmonics**
(2–10) sets the contour density. Feel and the band sliders work as above.

## Dodeca

Fly through the Poincaré dodecahedral space. Each pentagonal portal leads
back through its opposite with a 36° twist. The renderer lifts ten distinct
edges to the 120 spherical cells on S³. A wide-angle lens compresses distant
images toward the center so you can see several crossings ahead.

Gold pulses travel along closed Seifert fibers in the −X₃ direction. Cyan
filaments trace the rotating electric and magnetic directions around them.
Bass drives flight, lens breathing and illumination. Mids steer camera roll,
polarization and light flow. Highs bring out filaments, etching and distant
highlights.

Under Look, **Lens** (0.65–1.6) sets the magnification. **Fibers** (0–2)
sets the strand brightness; turn it down to zero to see just the portals.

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
cargo run --release -p aether-preview -- --effect orbifold --size 5120x2160 --start 4 --seconds 0.04 --frames target/orbifold
cargo run --release -p aether-preview -- --effect dodeca --size 5120x2160 --start 9 --seconds 0.04 --frames target/dodeca
```
