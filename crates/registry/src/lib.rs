// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Every effect Aether can show.
//!
//! Adding an effect is one crate implementing [`Effect`] and one line in
//! [`EFFECTS`]. The panel, settings, crossfades, and the contract tests below
//! pick it up from there.

use aether_effect::{Effect, EffectInfo};

/// One entry in the effect menu.
pub struct Entry {
    /// Static description of the effect.
    pub info: &'static EffectInfo,
    /// Builds a fresh instance.
    pub make: fn() -> Box<dyn Effect>,
}

impl Entry {
    /// The effect's name, accent, band roles, and controls.
    #[must_use]
    pub const fn info(&self) -> &'static EffectInfo {
        self.info
    }
}

/// The effects, in menu order. The first is the default.
pub static EFFECTS: &[Entry] = &[
    Entry {
        info: aether_kaleido::Kaleido::INFO,
        make: || Box::new(aether_kaleido::Kaleido::new()),
    },
    Entry {
        info: aether_orbifold::Orbifold::INFO,
        make: || Box::new(aether_orbifold::Orbifold::new()),
    },
    Entry { info: aether_dodeca::Dodeca::INFO, make: || Box::new(aether_dodeca::Dodeca::new()) },
];

/// The entry with this id, if there is one.
#[must_use]
pub fn find(id: &str) -> Option<&'static Entry> {
    EFFECTS.iter().find(|entry| entry.info().id == id)
}

/// The entry with this id, or the default effect.
#[must_use]
pub fn find_or_default(id: &str) -> &'static Entry {
    find(id).unwrap_or(&EFFECTS[0])
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use aether_effect::contract::{Harness, check};

    use super::EFFECTS;

    #[test]
    fn ids_are_unique_and_controls_are_named() {
        let mut ids = BTreeSet::new();
        for entry in EFFECTS {
            let info = entry.info();
            assert!(ids.insert(info.id), "{} is listed twice", info.id);
            let mut controls = BTreeSet::new();
            for control in info.controls {
                assert!(controls.insert(control.id), "{} has two {} controls", info.id, control.id);
                assert!(!control.label.is_empty() && !control.help.is_empty());
            }
            assert!(info.band_roles.iter().all(|role| !role.is_empty()));
        }
    }

    #[test]
    fn every_effect_keeps_the_contract() {
        let Some(harness) = Harness::new() else {
            eprintln!("no GPU adapter; skipping the effect contract");
            return;
        };
        for entry in EFFECTS {
            if let Err(error) = check(&harness, &|| (entry.make)()) {
                panic!("{}: {error}", entry.info().id);
            }
        }
    }
}
