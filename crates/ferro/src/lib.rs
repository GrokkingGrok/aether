// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Ferrofluid simulation.
//!
//! The crate owns the drops, the globs they form, and the imaginary field
//! that moves them. It does not import a graphics library. The renderer
//! melts the drops into one lit surface, raises spikes along the field, and
//! tints each glob like a relief map by distance from its center of mass.
//!
//! Loudness tightens the core and raises the spikes. The low, mid, and high
//! bands each feed a pole that orbits the core and stretches the fluid toward
//! itself. Mids swirl the fluid and turn the spike lattice. Highs make the
//! spikes finer and set their tips trembling. An accented low-end hit tears
//! the glob into pieces that bounce around, take new hues, and blend those
//! hues when they join again. Motion `0` freezes the fluid and its colors.

mod color;
mod sim;
mod vec3;

pub use color::{lab_from_hue, mean_hue, mix_hue};
pub use sim::{
    CAMERA_DISTANCE, Drop, FerroSim, Look, MAX_DROPS, Pole, Snapshot, Spikes, camera_eye,
};
pub use vec3::Vec3;
