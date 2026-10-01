// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {
    applySettings,
    encode,
    helloMessage,
    quitMessage,
    settingsMessage,
    settingsUpdate,
} from '../extension/protocol.js';

function assertEqual(actual, expected, label) {
    if (actual !== expected)
        throw new Error(`${label}: ${actual} !== ${expected}`);
}

function readFixture(name) {
    const path = GLib.build_filenamev([GLib.get_current_dir(), 'protocol', 'fixtures', name]);
    const file = Gio.File.new_for_path(path);
    const [, bytes] = file.load_contents(null);
    return new TextDecoder().decode(bytes);
}

const hello = JSON.parse(readFixture('hello.json'));
const message = helloMessage(hello.settings, hello.displays);
assertEqual(JSON.stringify(message), JSON.stringify(hello), 'hello');
assertEqual(encode(message).endsWith('\n'), true, 'hello newline');
assertEqual(JSON.parse(encode(message)).op, 'hello', 'hello op');

const settingsLine = JSON.parse(readFixture('settings.json'));
const update = settingsUpdate(hello.settings);
assertEqual(JSON.stringify(update), JSON.stringify(settingsLine), 'settings');
assertEqual(encode(update).endsWith('\n'), true, 'settings newline');

assertEqual(encode(quitMessage()), '{"op":"quit"}\n', 'quit');
assertEqual(JSON.parse(readFixture('quit.json')).op, 'quit', 'quit fixture');

const settings = {
    get_string(key) {
        const values = {
            'display-mode': 'single',
            'target-display': 'HDMI-1',
            'renderer-command': 'aether',
            effect: 'nebula',
        };
        return values[key];
    },
    get_double(key) {
        const values = {
            sensitivity: 1.5,
            dynamics: 0.7,
            release: 0.25,
            'emphasis-low': 0.5,
            'emphasis-high': 1.25,
            glow: 1.5,
            particles: 0.25,
            color: 0.4,
            motion: 1.1,
            size: 0.8,
        };
        return values[key];
    },
    get_boolean(key) {
        return key === 'panel-open' || key === 'symmetry';
    },
    get_int(key) {
        return key === 'nebula-seed' ? 42 : 0;
    },
};
const snapshot = settingsMessage(settings);
assertEqual(snapshot.display_mode, 'single', 'mode');
assertEqual(snapshot.target_display, 'HDMI-1', 'display');
assertEqual(snapshot.renderer_command, 'aether', 'command');
assertEqual(snapshot.effect, 'nebula', 'effect');
assertEqual(snapshot.sensitivity, 1.5, 'sensitivity');
assertEqual(snapshot.dynamics, 0.7, 'dynamics');
assertEqual(snapshot.release, 0.25, 'release');
assertEqual(snapshot.emphasis.low, 0.5, 'low');
assertEqual(snapshot.emphasis.high, 1.25, 'high');
assertEqual(snapshot.glow, 1.5, 'glow');
assertEqual(snapshot.particles, 0.25, 'particles');
assertEqual(snapshot.color, 0.4, 'color');
assertEqual(snapshot.motion, 1.1, 'motion');
assertEqual(snapshot.size, 0.8, 'size');
assertEqual(snapshot.symmetry, true, 'symmetry');
assertEqual(snapshot.nebula_seed, 42, 'seed');
assertEqual(snapshot.panel_open, true, 'panel');

const written = {};
const target = {
    set_string(key, value) {
        written[key] = value;
    },
    set_double(key, value) {
        written[key] = value;
    },
    set_boolean(key, value) {
        written[key] = value;
    },
    set_int(key, value) {
        written[key] = value;
    },
};
applySettings(target, {
    display_mode: 'nope',
    target_display: 'DP-3',
    renderer_command: '',
    effect: 'nope',
    sensitivity: 99,
    dynamics: Number.NaN,
    release: -1,
    emphasis: {low: -4, high: 8},
    glow: 9,
    particles: -1,
    color: Number.NaN,
    motion: 3,
    size: 9,
    symmetry: true,
    nebula_seed: 50000,
    panel_open: false,
});
assertEqual(written['display-mode'], 'single', 'mode clamp');
assertEqual(written['target-display'], 'DP-3', 'display write');
assertEqual(written['renderer-command'], 'aether', 'command fallback');
assertEqual(written.effect, 'string', 'effect fallback');
assertEqual(written.sensitivity, 4, 'sensitivity clamp');
assertEqual(written.dynamics, 0.7, 'dynamics fallback');
assertEqual(written.release, 0.1, 'release clamp');
assertEqual(written['emphasis-low'], 0, 'low clamp');
assertEqual(written['emphasis-high'], 2, 'high clamp');
assertEqual(written.glow, 2, 'glow clamp');
assertEqual(written.particles, 0, 'particles clamp');
assertEqual(written.color, 0, 'color fallback');
assertEqual(written.motion, 2, 'motion clamp');
assertEqual(written.size, 2, 'size clamp');
assertEqual(written.symmetry, true, 'symmetry on');
assertEqual(written['nebula-seed'], 9999, 'seed clamp');
assertEqual(written['panel-open'], false, 'panel closed');

applySettings(target, {nebula_seed: Number.NaN});
assertEqual(written['nebula-seed'], 1, 'seed fallback');
assertEqual(written.symmetry, false, 'symmetry off');

applySettings(target, {effect: 'ferro'});
assertEqual(written.effect, 'ferro', 'ferro kept');

applySettings(target, {effect: 'accrete'});
assertEqual(written.effect, 'accrete', 'accrete kept');

print('protocol ok');
