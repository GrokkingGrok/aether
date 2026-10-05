// SPDX-FileCopyrightText: 2026 grokkinggrok
// SPDX-License-Identifier: GPL-2.0-or-later

import Adw from 'gi://Adw?version=1';
import Gio from 'gi://Gio';
import Gtk from 'gi://Gtk?version=4';

import {
    ExtensionPreferences,
    gettext as _,
} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';

import {readDisplays} from './displays.js';

export default class AetherPreferences extends ExtensionPreferences {
    fillPreferencesWindow(window) {
        this.initTranslations();
        const settings = this.getSettings();
        const page = new Adw.PreferencesPage({
            title: _('General'),
            icon_name: 'preferences-system-symbolic',
        });
        window.add(page);

        const view = new Adw.PreferencesGroup({
            title: _('Visualizer'),
            description: _(
                'The system-menu row opens the view. Escape closes it. S hides the panel.',
            ),
        });
        page.add(view);
        view.add(effectRow(settings));
        view.add(displayRow(settings));

        const response = new Adw.PreferencesGroup({
            title: _('Response'),
        });
        page.add(response);
        response.add(spinRow(settings, 'sensitivity', _('Sensitivity'), 0.25, 4, 0.05));
        response.add(spinRow(settings, 'dynamics', _('Dynamics'), 0.35, 1.4, 0.05));
        response.add(spinRow(settings, 'release', _('Release'), 0.1, 0.5, 0.01));

        const balance = new Adw.PreferencesGroup({
            title: _('Balance'),
            description: _('Mids stay at full strength. These weights change the picture only.'),
        });
        page.add(balance);
        balance.add(spinRow(settings, 'emphasis-low', _('Low'), 0, 2, 0.05));
        balance.add(spinRow(settings, 'emphasis-high', _('High'), 0, 2, 0.05));

        const look = new Adw.PreferencesGroup({
            title: _('Look'),
            description: _(
                'Glow is shared. Particles: amount, ceiling, fluid, or limit. '
                + 'Color: hue, speed, or drift. '
                + 'Size sets the accrete average and the ferrofluid drops.',
            ),
        });
        page.add(look);
        look.add(spinRow(settings, 'glow', _('Glow'), 0, 2, 0.05));
        look.add(spinRow(settings, 'particles', _('Particles'), 0, 2, 0.05));
        look.add(spinRow(settings, 'color', _('Color'), 0, 1, 0.01));
        look.add(spinRow(settings, 'motion', _('Motion'), 0, 2, 0.05));
        look.add(spinRow(settings, 'size', _('Size'), 0, 2, 0.05));
        look.add(switchRow(
            settings,
            'symmetry',
            _('Mirror'),
            _('Symmetric nebula and accrete. String and ferrofluid ignore it.'),
        ));
        look.add(intRow(settings, 'nebula-seed', _('Seed'), 0, 9999, 1));

        const program = new Adw.PreferencesGroup({
            title: _('Program'),
        });
        page.add(program);
        program.add(commandRow(settings));
    }
}

function commandRow(settings) {
    const row = new Adw.EntryRow({
        title: _('Renderer command'),
    });
    settings.bind('renderer-command', row, 'text', Gio.SettingsBindFlags.DEFAULT);
    return row;
}

function effectRow(settings) {
    return stringCombo(settings, 'effect', _('Effect'), [
        _('Quantum string'),
        _('Nebula'),
        _('Ferrofluid'),
        _('Accrete'),
    ], [
        'string',
        'nebula',
        'ferro',
        'accrete',
    ]);
}

function displayRow(settings) {
    const saved = settings.get_string('target-display');
    const ids = [''];
    const labels = [_('Primary')];
    for (const display of readDisplays()) {
        const name = display.connector || '';
        if (!name || ids.includes(name))
            continue;
        ids.push(name);
        labels.push(display.primary ? `${name} (${_('primary')})` : name);
    }
    if (saved && !ids.includes(saved)) {
        ids.push(saved);
        labels.push(saved);
    }
    return stringCombo(settings, 'target-display', _('Display'), labels, ids);
}

function stringCombo(settings, key, title, labels, ids) {
    const model = new Gtk.StringList();
    for (const label of labels)
        model.append(label);
    const row = new Adw.ComboRow({
        title,
        model,
    });
    const select = () => {
        const index = Math.max(0, ids.indexOf(settings.get_string(key)));
        if (row.selected !== index)
            row.selected = index;
    };
    select();
    row.connect('notify::selected', () => {
        const next = ids[row.selected] ?? ids[0];
        if (settings.get_string(key) !== next)
            settings.set_string(key, next);
    });
    settings.connect(`changed::${key}`, select);
    return row;
}

function switchRow(settings, key, title, subtitle) {
    const row = new Adw.SwitchRow({
        title,
        subtitle,
    });
    settings.bind(key, row, 'active', Gio.SettingsBindFlags.DEFAULT);
    return row;
}

function intRow(settings, key, title, min, max, step) {
    const adjustment = new Gtk.Adjustment({
        lower: min,
        upper: max,
        step_increment: step,
        page_increment: step * 10,
        value: settings.get_int(key),
    });
    const row = new Adw.SpinRow({
        title,
        adjustment,
        digits: 0,
    });
    adjustment.connect('value-changed', () => {
        const next = Math.round(adjustment.value);
        if (settings.get_int(key) !== next)
            settings.set_int(key, next);
    });
    settings.connect(`changed::${key}`, () => {
        const stored = settings.get_int(key);
        if (Math.round(adjustment.value) !== stored)
            adjustment.value = stored;
    });
    return row;
}

function spinRow(settings, key, title, min, max, step) {
    const adjustment = new Gtk.Adjustment({
        lower: min,
        upper: max,
        step_increment: step,
        page_increment: step * 10,
        value: settings.get_double(key),
    });
    settings.bind(key, adjustment, 'value', Gio.SettingsBindFlags.DEFAULT);
    return new Adw.SpinRow({
        title,
        adjustment,
        digits: 2,
    });
}
