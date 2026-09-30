// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! A body that grows limbs and resorbs them.
//!
//! The crate owns the kernels. It does not import a graphics library. The
//! renderer marches the smooth union of those kernels as one lit surface.
//! Limbs rest on that surface as distinct lobes. A lower particle budget
//! resorbs the extra limbs; `0` clears the body at once. The background stays
//! empty. Motion `0` freezes the body and its colors. Mirror folds the
//! surface. Seed changes the flow without jumping the body.

mod sim;
mod vec3;

pub use sim::{AccreteSim, Limb, Look, MAX_EXTENT, Snapshot, camera_eye};
pub use vec3::Vec3;
