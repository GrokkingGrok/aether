// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

import Gio from 'gi://Gio';
import GObject from 'gi://GObject';

import {gettext as _} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as QuickSettings from 'resource:///org/gnome/shell/ui/quickSettings.js';

// Shipped with the extension. The -symbolic suffix lets the Shell recolor them.
const IDLE_ICON_FILE = 'icons/hicolor/scalable/status/aether-circle-symbolic.svg';
const ACTIVE_ICON_FILE = 'icons/hicolor/scalable/status/aether-active-symbolic.svg';
const FALLBACK_ICON = 'video-display-symbolic';
const RUNNING_ICON = 'media-playback-stop-symbolic';

/**
 * @param {string} extensionPath
 * @param {string} file
 * @returns {Gio.Icon | null}
 */
function loadIcon(extensionPath, file) {
    try {
        return Gio.icon_new_for_string(`${extensionPath}/${file}`);
    } catch {
        return null;
    }
}

/**
 * Status icon and system-menu row, following Caffeine's indicator.
 *
 * The glyph is not clickable. A press recognizer on it froze the session
 * when the top bar was clicked. The menu row is the only control.
 */
export const AetherIndicator = GObject.registerClass({
    GTypeName: 'AetherIndicator',
}, class AetherIndicator extends QuickSettings.SystemIndicator {
    _init(extensionPath, onToggle) {
        super._init();
        this._onToggle = onToggle;
        this._idleIcon = loadIcon(extensionPath, IDLE_ICON_FILE);
        this._activeIcon = loadIcon(extensionPath, ACTIVE_ICON_FILE);

        this._indicator = this._addIndicator();

        this._toggle = new QuickSettings.QuickToggle({
            title: _('Aether'),
            subtitle: _('Fullscreen visualizer'),
            toggleMode: false,
        });
        this._toggle.connectObject('clicked', () => this._pressed(), this);
        this.quickSettingsItems.push(this._toggle);
        this.setRunning(false);

        Main.panel.statusArea.quickSettings.addExternalIndicator(this);
    }

    /**
     * @param {boolean} running
     */
    setRunning(running) {
        const custom = running ? this._activeIcon : this._idleIcon;
        if (custom) {
            this._indicator.gicon = custom;
            this._toggle.gicon = custom;
        } else {
            const name = running ? RUNNING_ICON : FALLBACK_ICON;
            this._indicator.icon_name = name;
            this._toggle.iconName = name;
        }
        this._toggle.checked = running;
        this._toggle.subtitle = running
            ? _('Showing. Escape closes the view.')
            : _('Fullscreen visualizer');
    }

    destroy() {
        this._onToggle = null;
        for (const item of this.quickSettingsItems)
            item.destroy();
        this.quickSettingsItems = [];
        super.destroy();
    }

    _pressed() {
        if (this._onToggle)
            this._onToggle();
    }
});
