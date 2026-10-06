// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

// The app owns its settings, so the launcher only says which displays exist
// and when to close.

/**
 * Hello message the app reads from stdin.
 *
 * @param {object[]} displays
 */
export function helloMessage(displays) {
    return {
        op: 'hello',
        displays,
    };
}

/**
 * Quit message. The app also exits if stdin closes.
 */
export function quitMessage() {
    return {op: 'quit'};
}

/**
 * One JSON line, including the trailing newline the app splits on.
 *
 * @param {object} message
 */
export function encode(message) {
    return `${JSON.stringify(message)}\n`;
}
