# Aether

Aether is a fullscreen music visualizer for Linux. It listens to the default
PipeWire output and draws on the GPU. Run it on its own on any Wayland or X11
desktop, or add the optional GNOME Shell 50 extension and open it from the
system menu.

<table>
  <tr>
    <td width="33%"><img alt="Kaleidoscope, a mirrored fractal zoom" src="docs/images/kaleidoscope.webp"></td>
    <td width="33%"><img alt="Orbifold, the icosahedral field on a luminous globe" src="docs/images/orbifold.webp"></td>
    <td width="33%"><img alt="Dodeca, a flight through pentagonal portals" src="docs/images/dodeca.webp"></td>
  </tr>
  <tr>
    <td align="center">Kaleidoscope</td>
    <td align="center">Orbifold</td>
    <td align="center">Dodeca</td>
  </tr>
</table>

Kaleidoscope folds a fractal into mirrored wedges and zooms without running
out of precision. Orbifold maps the Hopf base of the Poincaré homology sphere
onto a luminous globe. Dodeca flies through the Poincaré dodecahedral space,
where each pentagonal portal leads back through its opposite with a 36° twist.
Orbifold and Dodeca are inspired by
[*The Intrinsic Geometry of Electromagnetism is the Poincaré Homology Sphere*](https://zenodo.org/records/24616012)
by [@WhatMathMeans](https://x.com/WhatMathMeans).

## Try it

Aether builds with Rust 1.95 or newer. That is the floor set by its
dependencies (egui 0.36); a newer compiler, including current stable, is fine.
Distro packages are often older than 1.95. When `rustc --version` is below
that, or Rust is not installed yet, install [rustup](https://rustup.rs) and
run:

```sh
rustup update stable
```

The build also needs PipeWire's headers, pkg-config, a C linker, and libclang
(the PipeWire bindings are generated with bindgen).

### Fedora

```sh
sudo dnf install gcc pkgconf-pkg-config pipewire-devel clang-devel
```

### Ubuntu and Debian

```sh
sudo apt install build-essential pkg-config libpipewire-0.3-dev libclang-dev
```

### Arch Linux

```sh
sudo pacman -S --needed gcc pkgconf pipewire clang
```

### Run it from a checkout

```sh
git clone https://github.com/GrokkingGrok/aether.git
cd aether
cargo run --release -p aether -- --windowed
```

Leave off `--windowed` to fill the display saved in settings. The first launch
uses the primary display.

### Install the app on its own

```sh
./scripts/install-local.sh --app-only
aether --windowed
```

That builds the release binary and copies it to `~/.local/bin/aether`. Cargo
can install the same binary into `~/.cargo/bin`, which a rustup shell already
has on `PATH`:

```sh
cargo install --path crates/app --locked
aether --windowed
```

Escape closes Aether. S hides and shows the panel.

### Optional: GNOME Shell 50

The extension is a launcher. It declares `"shell-version": ["50"]` in
`extension/metadata.json`, so it loads on GNOME Shell 50.

A Shell session often leaves `~/.local/bin` off `PATH`. The extension looks
up the `aether` command on `PATH`, then in `~/.local/bin`.
`scripts/install-local.sh` installs to that directory, which is what the menu
expects. `cargo install` alone lands in `~/.cargo/bin`, and the Shell may not
see it.

```sh
./scripts/install-local.sh
gnome-extensions enable aether@grokkinggrok
```

If the running Shell does not load a newly enabled extension, log out and
back in. Open the system menu and choose the Aether row. Choosing that row
again closes it. The glyph in the top bar is a status mark; the row is the
control.

To remove the extension and the binary `install-local.sh` copied:

```sh
gnome-extensions disable aether@grokkinggrok
rm -rf ~/.local/share/gnome-shell/extensions/aether@grokkinggrok
rm -f ~/.local/bin/aether
```

A Cargo install is removed with `cargo uninstall aether`. Settings in
`~/.config/aether/` stay until you delete that directory.

## The picture

Choose Kaleidoscope (the default), Orbifold, or Dodeca in the Effect menu.
Ten octave bands steer the picture. The panel on the left shows those bands,
how much the picture follows each one, and the feel and look of the current
effect.

Feel is Punch, Smoothness, Speed, and Glow. Settings live in
`~/.config/aether/settings.toml` and are owned by the app. Adding another
effect later is a new crate plus one line in the registry; the panel and
settings pick it up from there.

## Kaleidoscope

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

Look is a palette (Aurora, Ember, Opal, Abyss, Jewel, Solar) and a mirrors
stepper from 3 to 12.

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

## Development

`check.sh` runs rustfmt, pedantic clippy, the Rust tests, ESLint, the schema
compile, and the gjs tests. The JavaScript checks need Node.js. The schema
and gjs steps need `glib-compile-schemas` and `gjs`.

```sh
npm install
./check.sh
```

`aether-preview` renders an effect offline, through the real GPU path, from a
WAV file or a built-in song that works every band. The pictures above were
made that way.

```sh
cargo run --release -p aether-preview -- --seconds 32 --count 12 --sheet preview.png
cargo run --release -p aether-preview -- --effect orbifold --size 1920x1080 --start 22 --seconds 0.04 --frames target/orbifold
cargo run --release -p aether-preview -- --effect dodeca --size 1920x1080 --start 9 --seconds 0.04 --frames target/dodeca
```

## License

Aether is free software under [GPL-2.0-or-later](LICENSE).
