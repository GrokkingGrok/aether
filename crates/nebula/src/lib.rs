// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Nebulous fractal simulation.
//!
//! The crate owns the smoke's scale, pour, fold amount, evaporation, the
//! running hue, the light burst, and the gas and ejection puffs. It does not
//! import a graphics library. The renderer draws the tunnel from a
//! [`Snapshot`] and draws the puffs as a second, cheaper layer.
//!
//! Loudness and bass set the size and how far the smoke pours. The mouth
//! glides on that same low end, and it is allowed to leave the frame. Mids
//! move the folds. Air and high-mid raise evaporation, and flatness turns
//! stripped mass into gas. The Color slider sets how fast the hue drifts with
//! the pace of the sound. Onsets kick that hue, and a low-frequency onset
//! kicks it harder than a higher one. A beat speeds travel through the tunnel.
//! It does not snap the pose. Silence falls back through the same release.
//! Particle rate and speed follow the music, up to the Particles slider. Some
//! puffs are born on a complementary hue and settle toward the body color from
//! that moment.

mod color;
mod field;
mod pose;
mod sim;
mod vec3;

pub use color::gas_color;
pub use field::{MAX_ARM, arm_target, body_scale, camera_eye, core_light, evaporation, folds};
pub use sim::{Look, NebulaSim, Puff, Shape, Snapshot};
pub use vec3::Vec3;
