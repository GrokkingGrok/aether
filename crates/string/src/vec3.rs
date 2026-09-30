// SPDX-License-Identifier: GPL-2.0-or-later

//! A small vector used by the simulation. The renderer copies it into vertices.

/// A position, direction, or color triple.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    /// Horizontal axis, positive to the right of the rest pose.
    pub x: f32,
    /// Up.
    pub y: f32,
    /// Depth, positive toward the starting camera.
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

    /// Distance to `other`.
    #[must_use]
    pub fn distance(self, other: Self) -> f32 {
        self.sub(other).length()
    }

    /// Unit-length copy, or zero when `self` is too short to normalize.
    #[must_use]
    pub fn normalize_or_zero(self) -> Self {
        let length = self.length();
        if length > 1.0e-6 { self.scale(1.0 / length) } else { Self::new(0.0, 0.0, 0.0) }
    }

    /// Rotates `self` around `axis` by `angle` radians (Rodrigues).
    ///
    /// A zero axis leaves the vector unchanged.
    #[must_use]
    pub fn rotate_around(self, axis: Self, angle: f32) -> Self {
        let axis = axis.normalize_or_zero();
        if axis.length() <= 1.0e-6 {
            return self;
        }
        let (sin, cos) = angle.sin_cos();
        self.scale(cos)
            .add(axis.cross(self).scale(sin))
            .add(axis.scale(axis.dot(self) * (1.0 - cos)))
    }
}

/// `value` is a sample count or similar small length, exact as `f32`.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn len_f32(value: usize) -> f32 {
    value as f32
}

pub(crate) fn u32_from_usize(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

/// Non-negative finite value. Anything else becomes zero.
pub(crate) const fn positive(value: f32) -> f32 {
    if value.is_finite() { value.max(0.0) } else { 0.0 }
}

/// Truncates a non-negative finite value to a `usize` index.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn floor_index(value: f32) -> usize {
    if value.is_finite() && value > 0.0 { value as usize } else { 0 }
}
