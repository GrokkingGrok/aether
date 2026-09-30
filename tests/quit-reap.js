// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {RendererChild, quitAndReap, resolveCommand} from '../extension/process.js';

function assert(condition, label) {
    if (!condition)
        throw new Error(label);
}

function flush() {
    const loop = new GLib.MainLoop(null, false);
    GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
        loop.quit();
        return GLib.SOURCE_REMOVE;
    });
    loop.run();
}

function fakeChild({exited = false} = {}) {
    return {
        lines: [],
        killed: false,
        exited,
        writeLine(text) {
            this.lines.push(text);
        },
        forceExit() {
            this.killed = true;
            if (this._onExit && !this.exited) {
                this.exited = true;
                const callback = this._onExit;
                this._onExit = null;
                callback();
            }
        },
        onExit(callback) {
            if (this.exited) {
                callback();
                return;
            }
            this._onExit = callback;
        },
    };
}

function testDoneIsDeferred() {
    const child = fakeChild({exited: true});
    let done = false;
    const cancel = quitAndReap(child, 1000, () => {
        done = true;
    });
    assert(done === false, 'done ran inside quitAndReap');
    assert(typeof cancel === 'function', 'cancel missing');
    assert(child.lines[0] === '{"op":"quit"}\n', 'quit line');
    flush();
    assert(done === true, 'done did not run on the next turn');
}

function testCancelDropsTheIdle() {
    const child = fakeChild({exited: true});
    let done = false;
    const cancel = quitAndReap(child, 1000, () => {
        done = true;
    });
    cancel();
    flush();
    assert(done === false, 'cancel still ran done');
    assert(child.killed === true, 'cancel did not kill');
}

function testTimeoutKills() {
    const child = fakeChild();
    let done = false;
    quitAndReap(child, 40, () => {
        done = true;
    });
    const loop = new GLib.MainLoop(null, false);
    const watchdog = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 1000, () => {
        loop.quit();
        return GLib.SOURCE_REMOVE;
    });
    const poll = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 20, () => {
        if (!done)
            return GLib.SOURCE_CONTINUE;
        loop.quit();
        return GLib.SOURCE_REMOVE;
    });
    loop.run();
    GLib.source_remove(watchdog);
    if (!done)
        GLib.source_remove(poll);
    assert(child.killed === true, 'timeout did not kill');
    assert(done === true, 'timeout path did not finish');
}

function testSleepIsReaped() {
    const launcher = new Gio.SubprocessLauncher({
        flags: Gio.SubprocessFlags.STDIN_PIPE,
    });
    const proc = launcher.spawnv(['/usr/bin/sleep', '30']);
    const child = new RendererChild(proc);
    const pid = Number(proc.get_identifier());
    let done = false;
    try {
        quitAndReap(child, 150, () => {
            done = true;
        });
        const loop = new GLib.MainLoop(null, false);
        const watchdog = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 2000, () => {
            loop.quit();
            return GLib.SOURCE_REMOVE;
        });
        const poll = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 20, () => {
            if (!done)
                return GLib.SOURCE_CONTINUE;
            loop.quit();
            return GLib.SOURCE_REMOVE;
        });
        loop.run();
        GLib.source_remove(watchdog);
        if (!done)
            GLib.source_remove(poll);
        assert(done === true, 'sleep was not reaped');
        assert(proc.get_if_signaled() || proc.get_if_exited(), 'sleep still running');
    } finally {
        if (pid > 0 && GLib.file_test(`/proc/${pid}`, GLib.FileTest.EXISTS))
            proc.force_exit();
    }
}

const resolved = resolveCommand('true');
assert(resolved && resolved.endsWith('/true'), `true resolved to ${resolved}`);
assert(resolveCommand('aether-missing-command-9f3a') === null, 'missing command');
assert(resolveCommand('/usr/bin/true') === '/usr/bin/true', 'absolute command');
assert(resolveCommand('/no/such/aether') === null, 'missing path');

testDoneIsDeferred();
testCancelDropsTheIdle();
testTimeoutKills();
testSleepIsReaped();
print('quit-reap ok');
