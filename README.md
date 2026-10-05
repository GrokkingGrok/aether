# Aether

Fullscreen audio visualizer for GNOME Shell 50. Click the system status area, then the Aether row, to open it on the primary display. Escape closes it, and choosing that row again closes it too. The glyph in the top bar does not start it. A panel on the left chooses the display and the response, and it shows the six frequency bands from the default PipeWire output. S hides that panel. The same controls are in the extension settings.

The picture is a quantum string, a nebula, ferrofluid, or accrete. The string is a lit ribbon that bends, splits, bridges, and throws waves with the sound. The nebula is filamentary gas. It grows with the low end and thins when the highs rise. Mids move the folds. Ferrofluid is a glossy glob held in an imaginary field. Three poles orbit it, fed by the lows, mids, and highs, and draw spikes toward them. Loudness raises the spikes and stretches the glob along the field. Beats make it throb, and accented hits tear it into several globs that bounce off each other and the walls, then join again. Each piece takes its own hue, and globs mix their colors when they join. The color works like a relief map: it shifts the farther the surface is from the glob's center of mass, with faint contour lines. Accrete is a colony of lit bodies in the dark. Bass and sub bud new globs and suck the unsuccessful ones back in. Only some have the energy to break free on a given pulse, and a glob that gets free becomes a body that can grow smaller globs. Bodies merge when they meet and can separate again. Mids turn how the globs hang. Highs set how far they can travel. Size sets the average main body, from 10% of the screen height at 0 to 75% at 2. Loudness times the pace of the onsets moves that body around the average, and smaller globs stay in proportion. New globs grow out of the surface. Colors stay saturated, and the creases between globs stay dark so the surface still bubbles. Glow is bloom on all four. Particles scale the string. On the nebula they are a ceiling, and the music sets the rate and the speed. On the ferrofluid they are how much fluid there is, and Size sets its drops. On accrete they are the limit bass and sub can fill. Some nebula particles are born on a complementary color and ease back toward the color the body had when they appeared. Color is a hue offset on the string, the speed of the nebula's color, and hue drift on the ferrofluid and accrete. Mirror changes the nebula and accrete. Seed changes those and the ferrofluid. The extension starts the `aether` program. That program is installed to `~/.local/bin` and is not part of the extension directory.

## Build

```
./scripts/fetch-sysroot.sh   # only when .sysroot is missing
npm install
./check.sh
./scripts/install-local.sh
```

`check.sh` runs rustfmt, pedantic clippy, the Rust tests, ESLint, the schema compile, and the gjs tests.

If the running Shell does not load a newly enabled extension, log out and back in. Open the system menu and choose Aether. Escape closes the view.
