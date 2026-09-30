// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

// Mutter's GetCurrentState tuples, in the order the interface declares them.
const MODE_WIDTH = 1;
const MODE_HEIGHT = 2;
const MODE_PROPS = 6;

const DISPLAY_CONFIG = `
<node>
  <interface name="org.gnome.Mutter.DisplayConfig">
    <method name="GetCurrentState">
      <arg name="serial" direction="out" type="u"/>
      <arg name="monitors" direction="out" type="a((ssss)a(siiddada{sv})a{sv})"/>
      <arg name="logical_monitors" direction="out" type="a(iiduba(ssss)a{sv})"/>
      <arg name="properties" direction="out" type="a{sv}"/>
    </method>
  </interface>
</node>`;

/**
 * Logical displays from a Mutter `GetCurrentState` result.
 *
 * Width and height are the current mode divided by the output scale, in
 * logical pixels. Connector order follows the logical-monitor list.
 *
 * @param {Array} physical Monitors argument from GetCurrentState.
 * @param {Array} logical Logical monitors argument from GetCurrentState.
 */
export function displaysFromState(physical, logical) {
    const sizes = new Map();
    for (const monitor of physical) {
        const connector = monitor[0][0];
        const mode = monitor[1].find(candidate => isCurrent(candidate[MODE_PROPS]));
        if (mode)
            sizes.set(connector, {width: mode[MODE_WIDTH], height: mode[MODE_HEIGHT]});
    }

    return logical.map(entry => {
        const [x, y, scale, , primary, monitors] = entry;
        const connector = monitors[0][0];
        const size = sizes.get(connector) ?? {width: 0, height: 0};
        const safeScale = scale || 1;
        return {
            connector,
            x,
            y,
            width: Math.round(size.width / safeScale),
            height: Math.round(size.height / safeScale),
            primary: Boolean(primary),
            scale: safeScale,
        };
    });
}

/**
 * Displays the Shell already has, in logical pixels.
 *
 * `connectors[i]` is the connector for display index `i`. Logical-monitor
 * number is that index. An empty connector leaves matching to position
 * and size. Geometry is already in logical pixels, so it is not divided
 * by scale again.
 *
 * @param {Array<{x: number, y: number, width: number, height: number}>} geometries
 * @param {number[]} scales
 * @param {number} primaryIndex
 * @param {string[]} connectors
 */
export function displaysFromLayout(geometries, scales, primaryIndex, connectors) {
    return geometries.map((geometry, index) => ({
        connector: connectors[index] || '',
        x: geometry.x,
        y: geometry.y,
        width: geometry.width,
        height: geometry.height,
        primary: index === primaryIndex,
        scale: scales[index] || 1,
    }));
}

/**
 * Connected displays, or an empty list if the compositor cannot be asked.
 *
 * This calls Mutter on the session bus. The Shell must not use it.
 * Mutter serves that bus on the Shell's main loop, so a synchronous call
 * from the Shell waits out the bus timeout and the desktop stops painting.
 * The extension reads `global.display` through {@link displaysFromLayout}.
 */
export function readDisplays() {
    try {
        const Proxy = Gio.DBusProxy.makeProxyWrapper(DISPLAY_CONFIG);
        const proxy = new Proxy(
            Gio.DBus.session,
            'org.gnome.Mutter.DisplayConfig',
            '/org/gnome/Mutter/DisplayConfig',
        );
        const state = proxy.GetCurrentStateSync();
        return displaysFromState(state[1], state[2]);
    } catch {
        return [];
    }
}

function isCurrent(props) {
    if (!props || !Object.hasOwn(props, 'is-current'))
        return false;
    const value = props['is-current'];
    if (value instanceof GLib.Variant)
        return value.deep_unpack() === true;
    return value === true;
}
