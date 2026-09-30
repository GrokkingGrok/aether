// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Ferrofluid simulation.
//!
//! The crate owns the droplets, the pull, and which magnet is armed. It does
//! not import a graphics library. The renderer draws the droplets as one
//! goopy surface. The magnet in the middle is never drawn.
//!
//! The fluid starts gooped on the four edges while the center magnet pulls.
//! When that magnet holds about 95% of the fluid, the edges take over. When
//! the edges hold about 95%, the center pulls again. Loudness and the low end
//! strengthen the pull. Higher bands shiver the surface. Motion `0` freezes it.

mod sim;
mod vec2;

pub use sim::{Bead, FerroSim, Look, Pole, Snapshot};
pub use vec2::Vec2;
