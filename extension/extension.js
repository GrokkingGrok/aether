// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

import GLib from 'gi://GLib';

import {Extension, gettext as _} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {displaysFromLayout} from './displays.js';
import {AetherIndicator} from './indicator.js';
import {
    applySettings,
    encode,
    helloMessage,
    settingsMessage,
    settingsUpdate,
} from './protocol.js';
import {quitAndReap, resolveCommand, spawnRenderer} from './process.js';

// Long enough for the renderer to leave fullscreen, short enough that
// disable() does not wait on a stuck process.
const QUIT_TIMEOUT_MS = 400;

// One activation can deliver two clicked signals. Ignore the second so
// it cannot immediately close what the first one opened.
const CLICK_LOCK_MS = 250;

// Wait until the menu click, its close, and mutter's pointer-rest focus
// callback have all left the main loop. Opening the window any sooner
// deadlocks the compositor before the renderer logs a line.
const START_DELAY_MS = 500;

export default class AetherExtension extends Extension {
    enable() {
        this.initTranslations();
        this._settings = this.getSettings();
        this._applying = false;
        this._settingsChanged = this._settings.connect('changed', () => this._pushSettings());
        this._child = null;
        this._cancelQuit = null;
        this._startIdle = 0;
        this._clickLock = 0;
        this._indicator = new AetherIndicator(this.path, () => this._toggle());
    }

    disable() {
        this._clearSources();
        if (this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        }
        if (this._cancelQuit) {
            this._cancelQuit();
            this._cancelQuit = null;
        }
        if (this._child) {
            const child = this._child;
            this._child = null;
            child.forceExit();
        }
        if (this._settings && this._settingsChanged)
            this._settings.disconnect(this._settingsChanged);
        this._settingsChanged = 0;
        this._settings = null;
    }

    _toggle() {
        if (this._clickLock || this._cancelQuit)
            return;
        this._armClickLock();
        log('aether: menu toggle');
        if (this._child)
            this._stop();
        else
            this._queueStart();
    }

    _queueStart() {
        if (this._startIdle)
            return;
        this._startIdle = GLib.timeout_add(GLib.PRIORITY_DEFAULT, START_DELAY_MS, () => {
            this._startIdle = 0;
            if (!this._settings || this._child)
                return GLib.SOURCE_REMOVE;
            this._closeSystemMenu();
            this._start();
            return GLib.SOURCE_REMOVE;
        });
    }

    _start() {
        const command = resolveCommand(this._settings.get_string('renderer-command'));
        if (!command) {
            Main.notify(_('Aether'), _('The visualizer program is not installed.'));
            this._syncIndicator();
            return;
        }

        const displays = this._shellDisplays();
        const summary = displays
            .map(display => `${display.connector || '?'}@${display.x},${display.y}`)
            .join(' ');
        log(`aether: displays ${summary || 'none'}`);
        log(`aether: spawning ${command}`);

        let child;
        try {
            child = spawnRenderer(command);
        } catch {
            Main.notify(_('Aether'), _('The visualizer could not start.'));
            this._syncIndicator();
            return;
        }

        child.onStdout(line => this._onRendererLine(line));
        child.onExit(() => {
            if (this._child === child)
                this._child = null;
            this._syncIndicator();
        });

        try {
            const message = helloMessage(settingsMessage(this._settings), displays);
            child.writeLine(encode(message));
            log('aether: hello sent');
        } catch {
            child.forceExit();
            Main.notify(_('Aether'), _('The visualizer could not start.'));
            this._syncIndicator();
            return;
        }
        this._child = child;
        this._syncIndicator();
    }

    _stop() {
        const child = this._child;
        if (!child)
            return;
        this._child = null;
        this._syncIndicator();
        this._cancelQuit = quitAndReap(child, QUIT_TIMEOUT_MS, () => {
            this._cancelQuit = null;
        });
    }

    // In-process monitor state. A session-bus GetCurrentState from here
    // cannot be answered until this function returns.
    _shellDisplays() {
        try {
            const display = global.display;
            const count = display.get_n_monitors();
            const geometries = [];
            const scales = [];
            for (let index = 0; index < count; index++) {
                geometries.push(display.get_monitor_geometry(index));
                scales.push(display.get_monitor_scale(index));
            }
            const connectors = new Array(count).fill('');
            const logicals = global.backend.get_monitor_manager().get_logical_monitors();
            for (const logical of logicals) {
                const index = logical.get_number();
                const monitors = logical.get_monitors();
                if (index >= 0 && index < count && monitors.length > 0)
                    connectors[index] = monitors[0].get_connector();
            }
            return displaysFromLayout(
                geometries,
                scales,
                display.get_primary_monitor(),
                connectors,
            );
        } catch (error) {
            log(`aether: displays failed: ${error.message}`);
            return [];
        }
    }

    _pushSettings() {
        if (this._applying || !this._child || !this._settings)
            return;
        try {
            this._child.writeLine(encode(settingsUpdate(settingsMessage(this._settings))));
        } catch (error) {
            log(`aether: settings: ${error.message}`);
        }
    }

    _onRendererLine(line) {
        log(line.startsWith('aether:') ? line : `aether: ${line}`);
        if (!this._settings)
            return;
        let message;
        try {
            message = JSON.parse(line);
        } catch (error) {
            log(`aether: stdout: ${error.message}`);
            return;
        }
        if (!message || message.op !== 'settings' || !message.settings)
            return;
        this._applying = true;
        try {
            applySettings(this._settings, message.settings);
        } catch (error) {
            log(`aether: settings write: ${error.message}`);
        } finally {
            this._applying = false;
        }
    }

    _syncIndicator() {
        if (this._indicator)
            this._indicator.setRunning(this._child !== null);
    }

    _closeSystemMenu() {
        const menu = Main.panel.statusArea.quickSettings?.menu;
        if (menu)
            menu.close();
    }

    _armClickLock() {
        if (this._clickLock)
            GLib.source_remove(this._clickLock);
        this._clickLock = GLib.timeout_add(GLib.PRIORITY_DEFAULT, CLICK_LOCK_MS, () => {
            this._clickLock = 0;
            return GLib.SOURCE_REMOVE;
        });
    }

    _clearSources() {
        if (this._startIdle) {
            GLib.source_remove(this._startIdle);
            this._startIdle = 0;
        }
        if (this._clickLock) {
            GLib.source_remove(this._clickLock);
            this._clickLock = 0;
        }
    }
}
