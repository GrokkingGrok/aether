// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

import GLib from 'gi://GLib';

import {displaysFromLayout, displaysFromState, readDisplays} from '../extension/displays.js';

function assertEqual(actual, expected, label) {
    if (actual !== expected)
        throw new Error(`${label}: ${JSON.stringify(actual)} !== ${JSON.stringify(expected)}`);
}

function monitor(connector, modes) {
    return [[connector, 'vendor', 'product', 'serial'], modes, {}];
}

function mode(width, height, current) {
    const props = current ? {'is-current': true} : {};
    return [`${width}x${height}`, width, height, 60, 1, [1], props];
}

const physical = [
    monitor('HDMI-1', [mode(1920, 1080, true), mode(1280, 720, false)]),
    monitor('DP-3', [mode(1920, 1080, true)]),
];
const logical = [
    [0, 1080, 1, 0, false, [['DP-3', 'GWD', 'ARZOPA', 'Y']], {}],
    [0, 0, 1, 0, true, [['HDMI-1', 'SAM', 'C27F591', 'X']], {}],
];

const displays = displaysFromState(physical, logical);
assertEqual(displays.length, 2, 'count');
assertEqual(displays[0].connector, 'DP-3', 'order');
assertEqual(displays[0].y, 1080, 'dp y');
assertEqual(displays[0].width, 1920, 'dp width');
assertEqual(displays[0].primary, false, 'dp primary');
assertEqual(displays[1].connector, 'HDMI-1', 'hdmi');
assertEqual(displays[1].primary, true, 'hdmi primary');
assertEqual(displays[1].x, 0, 'hdmi x');

const scaled = displaysFromState(
    [monitor('HDMI-1', [mode(3840, 2160, true)])],
    [[0, 0, 2, 0, true, [['HDMI-1', 'SAM', 'C27F591', 'X']], {}]],
);
assertEqual(scaled[0].width, 1920, 'scale width');
assertEqual(scaled[0].height, 1080, 'scale height');
assertEqual(scaled[0].scale, 2, 'scale');

const rounded = displaysFromState(
    [monitor('HDMI-1', [mode(1000, 1000, true)])],
    [[0, 0, 1.5, 0, true, [['HDMI-1', 'V', 'P', 'S']], {}]],
);
assertEqual(rounded[0].width, 667, 'round width');

const variantProps = {'is-current': GLib.Variant.new_boolean(true)};
const variantMode = ['1920x1080', 1920, 1080, 60, 1, [1], variantProps];
const fromVariant = displaysFromState(
    [[['HDMI-1', 'V', 'P', 'S'], [variantMode], {}]],
    [[10, 20, 1, 0, true, [['HDMI-1', 'V', 'P', 'S']], {}]],
);
assertEqual(fromVariant[0].width, 1920, 'variant width');
assertEqual(fromVariant[0].x, 10, 'variant x');

const missing = displaysFromState(
    [monitor('HDMI-1', [mode(1920, 1080, false)])],
    [[0, 0, 1, 0, true, [['HDMI-1', 'V', 'P', 'S']], {}]],
);
assertEqual(missing[0].width, 0, 'no current mode');

const laidOut = displaysFromLayout(
    [
        {x: 0, y: 1080, width: 1920, height: 1080},
        {x: 0, y: 0, width: 1920, height: 1080},
    ],
    [1, 1],
    1,
    ['DP-3', 'HDMI-1'],
);
assertEqual(laidOut[0].connector, 'DP-3', 'layout connector');
assertEqual(laidOut[0].y, 1080, 'layout y');
assertEqual(laidOut[0].primary, false, 'layout secondary');
assertEqual(laidOut[1].connector, 'HDMI-1', 'layout hdmi');
assertEqual(laidOut[1].primary, true, 'layout primary');

const unscaled = displaysFromLayout(
    [{x: 0, y: 0, width: 1920, height: 1080}],
    [0],
    0,
    [],
);
assertEqual(unscaled[0].connector, '', 'missing connector');
assertEqual(unscaled[0].scale, 1, 'missing scale');
assertEqual(unscaled[0].width, 1920, 'layout keeps logical width');

const live = readDisplays();
if (!Array.isArray(live))
    throw new Error('readDisplays did not return a list');
const primaries = live.filter(display => display.primary);
if (live.length > 0 && primaries.length !== 1)
    throw new Error(`expected one primary: ${JSON.stringify(live)}`);
for (const display of live) {
    if (!display.connector)
        throw new Error(`missing connector: ${JSON.stringify(display)}`);
    if (display.width <= 0 || display.height <= 0)
        throw new Error(`bad size: ${JSON.stringify(display)}`);
}

print('displays ok');
