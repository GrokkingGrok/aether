// SPDX-License-Identifier: GPL-2.0-or-later

//! A small vector used by the ferrofluid simulation.

/// A position or a direction in the fluid's space.
///
/// Y is up. The camera looks toward the origin from positive Z.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    /// Horizontal axis, positive to the right.
    pub x: f32,
    /// Vertical axis, positive up.
    pub y: f32,
    /// Depth axis, positive toward the camera at rest.
    pub z: f32,
}

impl Vec3 {
    /// A vector with the given components.
    #[must_use]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// Component-wise sum.
    #[must_use]
    pub const fn add(self, other: Self) -> Self {
        Self { x: self.x + other.x, y: self.y + other.y, z: self.z + other.z }
    }

    /// Component-wise difference.
    #[must_use]
    pub const fn sub(self, other: Self) -> Self {
        Self { x: self.x - other.x, y: self.y - other.y, z: self.z - other.z }
    }

    /// Scales every component by `factor`.
    #[must_use]
    pub const fn scale(self, factor: f32) -> Self {
        Self { x: self.x * factor, y: self.y * factor, z: self.z * factor }
    }

    /// Dot product.
    #[must_use]
    pub const fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    /// Cross product.
    #[must_use]
    pub const fn cross(self, other: Self) -> Self {
        Self {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }

    /// Euclidean length.
    #[must_use]
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// Unit-length copy, or zero when `self` is too short to normalize.
    #[must_use]
    pub fn normalize_or_zero(self) -> Self {
        let length = self.length();
        if length > 1.0e-6 { self.scale(1.0 / length) } else { Self::new(0.0, 0.0, 0.0) }
    }
}
