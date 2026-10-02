// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! A colony of bodies that bud, break away, merge, and resorb.
//!
//! The crate owns the kernels. It does not import a graphics library. The
//! renderer marches the smooth union of those kernels as one lit surface.
//! Bass and sub raise globs and draw the unsuccessful ones back in. A glob
//! that breaks free is a body of its own. Mids turn how they hang. Highs set
//! how far they travel. Size is the average main body. Loudness times the
//! pace of the onsets moves that body between 10% and 75% of the screen
//! height, and smaller globs stay in proportion. The surface boils with the
//! music: children are blisters on a body, and a new one starts on that body.
//! The background stays empty. Motion `0` freezes the bodies, their colors,
//! the boil, and their size. Mirror folds the surface. Seed changes the
//! resting arrangement without jumping the bodies.

mod sim;
mod vec3;

pub use sim::{AccreteSim, Limb, Look, MAX_EXTENT, Snapshot, camera_eye};
pub use vec3::Vec3;
