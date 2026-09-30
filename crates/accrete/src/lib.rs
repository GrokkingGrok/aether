// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! A colony of bodies that bud, break away, merge, and resorb.
//!
//! The crate owns the kernels. It does not import a graphics library. The
//! renderer marches the smooth union of those kernels as one lit surface.
//! Bass and sub raise globs and draw the unsuccessful ones back in. A glob
//! that breaks free is a body of its own. Mids turn how they hang. Highs set
//! how far they travel. The background stays empty. Motion `0` freezes the
//! bodies and their colors. Mirror folds the surface. Seed changes the
//! resting arrangement without jumping the bodies.

mod sim;
mod vec3;

pub use sim::{AccreteSim, Limb, Look, MAX_EXTENT, Snapshot, camera_eye};
pub use vec3::Vec3;
