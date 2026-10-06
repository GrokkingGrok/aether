// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {encode, helloMessage, quitMessage} from '../extension/protocol.js';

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
const message = helloMessage(hello.displays);
assertEqual(JSON.stringify(message), JSON.stringify(hello), 'hello');
assertEqual(encode(message).endsWith('\n'), true, 'hello newline');
assertEqual(encode(message).split('\n').length, 2, 'hello is one line');
assertEqual(JSON.parse(encode(message)).op, 'hello', 'hello op');

assertEqual(encode(quitMessage()), '{"op":"quit"}\n', 'quit');
assertEqual(JSON.parse(readFixture('quit.json')).op, 'quit', 'quit fixture');

print('protocol ok');
