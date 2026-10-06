// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {encode, quitMessage} from './protocol.js';

/**
 * Absolute path for a renderer command.
 *
 * A bare name is looked up on `PATH`, then in `~/.local/bin`, because a
 * Shell session often omits that directory. A path is used as given.
 *
 * @param {string} name
 * @returns {string|null}
 */
export function resolveCommand(name) {
    if (name.includes('/'))
        return GLib.file_test(name, GLib.FileTest.IS_EXECUTABLE) ? name : null;

    const onPath = GLib.find_program_in_path(name);
    if (onPath)
        return onPath;

    const local = GLib.build_filenamev([GLib.get_home_dir(), '.local', 'bin', name]);
    if (GLib.file_test(local, GLib.FileTest.IS_EXECUTABLE))
        return local;
    return null;
}

/**
 * Spawn `command` with stdin, stdout, and stderr piped.
 *
 * Both output pipes are drained. Leaving either unread would fill the pipe
 * and stall the renderer. The Shell journal does not keep output the child
 * inherits. Stdout lines go to the journal; the caller reads them with
 * {@link RendererChild#onStdout}.
 *
 * @param {string} command
 */
export function spawnRenderer(command) {
    const launcher = new Gio.SubprocessLauncher({
        flags: Gio.SubprocessFlags.STDIN_PIPE
            | Gio.SubprocessFlags.STDOUT_PIPE
            | Gio.SubprocessFlags.STDERR_PIPE,
    });
    return new RendererChild(launcher.spawnv([command]));
}

/**
 * The renderer process, spoken to through stdin.
 */
export class RendererChild {
    /**
     * @param {Gio.Subprocess} proc
     */
    constructor(proc) {
        this._proc = proc;
        this._stdin = proc.get_stdin_pipe();
        this._callbacks = [];
        this._waiting = false;
        this._onStdout = null;
        const stderr = proc.get_stderr_pipe();
        if (stderr) {
            this._stderr = new Gio.DataInputStream({
                base_stream: stderr,
                close_base_stream: true,
            });
            this._readStderr();
        }
        const stdout = proc.get_stdout_pipe();
        if (stdout) {
            this._stdout = new Gio.DataInputStream({
                base_stream: stdout,
                close_base_stream: true,
            });
            this._readStdout();
        }
    }

    /**
     * Run `callback` for each stdout line. The pipe is drained either way,
     * including when a test child was spawned without an stdout pipe.
     *
     * @param {(line: string) => void} callback
     */
    onStdout(callback) {
        this._onStdout = callback;
    }

    _readStdout() {
        this._stdout.read_line_async(GLib.PRIORITY_DEFAULT, null, (stream, result) => {
            let line;
            try {
                [line] = stream.read_line_finish_utf8(result);
            } catch (error) {
                log(`aether: stdout: ${error.message}`);
                return;
            }
            if (line === null)
                return;
            if (line && this._onStdout)
                this._onStdout(line);
            this._readStdout();
        });
    }

    _readStderr() {
        this._stderr.read_line_async(GLib.PRIORITY_DEFAULT, null, (stream, result) => {
            let line;
            try {
                [line] = stream.read_line_finish_utf8(result);
            } catch (error) {
                log(`aether: stderr: ${error.message}`);
                return;
            }
            if (line === null)
                return;
            if (line)
                log(line.startsWith('aether:') ? line : `aether: ${line}`);
            this._readStderr();
        });
    }

    /**
     * Write one protocol line. `text` includes its trailing newline.
     *
     * @param {string} text
     */
    writeLine(text) {
        if (!this._stdin)
            throw new Error('renderer stdin is closed');
        const [ok] = this._stdin.write_all(new TextEncoder().encode(text), null);
        if (!ok)
            throw new Error('renderer stdin write failed');
    }

    /**
     * SIGKILL. The wait registered by {@link onExit} still reaps the process.
     */
    forceExit() {
        try {
            this._proc.force_exit();
        } catch {
            // Already gone.
        }
    }

    /**
     * Run `callback` once `wait` has reaped the process.
     *
     * The callback is asynchronous for a live `Gio.Subprocess`. Cancelling
     * that wait would leave a zombie, so disable() kills and lets this finish.
     *
     * @param {() => void} callback
     */
    onExit(callback) {
        this._callbacks.push(callback);
        if (this._waiting)
            return;
        this._waiting = true;
        this._proc.wait_async(null, (proc, result) => {
            try {
                proc.wait_finish(result);
            } catch {
                // The process is still reaped when wait_finish returns an error.
            }
            const callbacks = this._callbacks.splice(0);
            for (const queued of callbacks)
                queued();
        });
    }
}

/**
 * Ask the child to quit, then kill it if it outlives `timeoutMs`.
 *
 * `done` runs from a later main-loop turn after the child exits, so the
 * caller can store the returned cancel function first. Cancel removes that
 * turn and the kill timeout, then SIGKILLs the child. The wait is left
 * running so the process is reaped.
 *
 * @param {object} child Object with writeLine, forceExit, and onExit.
 * @param {number} timeoutMs Milliseconds before SIGKILL.
 * @param {() => void} done
 * @returns {() => void}
 */
export function quitAndReap(child, timeoutMs, done) {
    let settled = false;
    let timeoutId = 0;
    let idleId = 0;

    const clearSources = () => {
        if (timeoutId) {
            GLib.source_remove(timeoutId);
            timeoutId = 0;
        }
        if (idleId) {
            GLib.source_remove(idleId);
            idleId = 0;
        }
    };

    const settle = () => {
        if (settled)
            return;
        settled = true;
        clearSources();
        done();
    };

    try {
        child.writeLine(encode(quitMessage()));
    } catch {
        child.forceExit();
    }

    timeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, timeoutMs, () => {
        timeoutId = 0;
        if (!settled)
            child.forceExit();
        return GLib.SOURCE_REMOVE;
    });

    child.onExit(() => {
        if (settled)
            return;
        idleId = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
            idleId = 0;
            settle();
            return GLib.SOURCE_REMOVE;
        });
    });

    return () => {
        if (settled)
            return;
        settled = true;
        clearSources();
        child.forceExit();
    };
}
