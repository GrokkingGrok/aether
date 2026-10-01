// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

/**
 * Hello message the renderer reads from stdin.
 *
 * @param {object} settings
 * @param {object[]} displays
 */
export function helloMessage(settings, displays) {
    return {
        op: 'hello',
        settings,
        displays,
    };
}

/**
 * Live settings. The renderer keeps the display list from the hello.
 *
 * @param {object} settings
 */
export function settingsUpdate(settings) {
    return {
        op: 'settings',
        settings,
    };
}

/**
 * Quit message. The renderer also exits if stdin closes.
 */
export function quitMessage() {
    return {op: 'quit'};
}

/**
 * One JSON line, including the trailing newline the renderer splits on.
 *
 * @param {object} message
 */
export function encode(message) {
    return `${JSON.stringify(message)}\n`;
}

/**
 * Settings snapshot carried by a hello or settings message.
 *
 * A new emphasis axis is a GSettings key, a field under `emphasis`, a protocol
 * axis, and a preferences row. The default weight is 1.
 *
 * @param {{
 *   get_string: (key: string) => string,
 *   get_double: (key: string) => number,
 *   get_boolean: (key: string) => boolean,
 *   get_int: (key: string) => number,
 * }} settings
 */
export function settingsMessage(settings) {
    return {
        display_mode: settings.get_string('display-mode'),
        target_display: settings.get_string('target-display'),
        renderer_command: settings.get_string('renderer-command'),
        effect: settings.get_string('effect'),
        sensitivity: settings.get_double('sensitivity'),
        dynamics: settings.get_double('dynamics'),
        release: settings.get_double('release'),
        emphasis: {
            low: settings.get_double('emphasis-low'),
            high: settings.get_double('emphasis-high'),
        },
        glow: settings.get_double('glow'),
        particles: settings.get_double('particles'),
        color: settings.get_double('color'),
        motion: settings.get_double('motion'),
        size: settings.get_double('size'),
        symmetry: settings.get_boolean('symmetry'),
        nebula_seed: settings.get_int('nebula-seed'),
        panel_open: settings.get_boolean('panel-open'),
    };
}

const EFFECTS = new Set(['string', 'nebula', 'ferro', 'accrete']);
const MODES = new Set(['single', 'mirror', 'span']);

/**
 * Writes a renderer snapshot into GSettings.
 *
 * Numbers are clamped to the schema ranges first. An out-of-range value
 * would throw and leave the panel and the stored settings apart.
 *
 * @param {{
 *   set_string: (key: string, value: string) => void,
 *   set_double: (key: string, value: number) => void,
 *   set_boolean: (key: string, value: boolean) => void,
 *   set_int: (key: string, value: number) => void,
 * }} target
 * @param {object} snapshot
 */
export function applySettings(target, snapshot) {
    const mode = MODES.has(snapshot.display_mode) ? snapshot.display_mode : 'single';
    const effect = EFFECTS.has(snapshot.effect) ? snapshot.effect : 'string';
    const command = typeof snapshot.renderer_command === 'string' && snapshot.renderer_command
        ? snapshot.renderer_command
        : 'aether';
    const display = typeof snapshot.target_display === 'string' ? snapshot.target_display : '';
    const emphasis = snapshot.emphasis ?? {};

    target.set_string('display-mode', mode);
    target.set_string('target-display', display);
    target.set_string('renderer-command', command);
    target.set_string('effect', effect);
    target.set_double('sensitivity', clamp(snapshot.sensitivity, 0.25, 4, 1));
    target.set_double('dynamics', clamp(snapshot.dynamics, 0.35, 1.4, 0.7));
    target.set_double('release', clamp(snapshot.release, 0.1, 0.5, 0.25));
    target.set_double('emphasis-low', clamp(emphasis.low, 0, 2, 1));
    target.set_double('emphasis-high', clamp(emphasis.high, 0, 2, 1));
    target.set_double('glow', clamp(snapshot.glow, 0, 2, 1));
    target.set_double('particles', clamp(snapshot.particles, 0, 2, 1));
    target.set_double('color', clamp(snapshot.color, 0, 1, 0));
    target.set_double('motion', clamp(snapshot.motion, 0, 2, 1));
    target.set_double('size', clamp(snapshot.size, 0, 2, 1));
    target.set_boolean('symmetry', snapshot.symmetry === true);
    target.set_int('nebula-seed', clampInt(snapshot.nebula_seed, 0, 9999, 1));
    target.set_boolean('panel-open', snapshot.panel_open !== false);
}

function clamp(value, min, max, fallback) {
    if (typeof value !== 'number' || !Number.isFinite(value))
        return fallback;
    return Math.min(max, Math.max(min, value));
}

function clampInt(value, min, max, fallback) {
    if (typeof value !== 'number' || !Number.isFinite(value))
        return fallback;
    return Math.min(max, Math.max(min, Math.round(value)));
}
