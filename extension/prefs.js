// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

import Adw from 'gi://Adw?version=1';
import Gio from 'gi://Gio';

import {
    ExtensionPreferences,
    gettext as _,
} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';

export default class AetherPreferences extends ExtensionPreferences {
    fillPreferencesWindow(window) {
        this.initTranslations();
        const settings = this.getSettings();
        const page = new Adw.PreferencesPage({
            title: _('General'),
            icon_name: 'preferences-system-symbolic',
        });
        window.add(page);

        const group = new Adw.PreferencesGroup({
            title: _('Aether'),
            description: _(
                'The Aether row in the system menu opens the visualizer. '
                + 'Its panel holds every setting and saves them itself. '
                + 'S hides the panel and Escape closes Aether.',
            ),
        });
        page.add(group);

        const command = new Adw.EntryRow({
            title: _('Aether command'),
        });
        settings.bind('renderer-command', command, 'text', Gio.SettingsBindFlags.DEFAULT);
        group.add(command);
    }
}
