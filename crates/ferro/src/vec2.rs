// SPDX-License-Identifier: GPL-2.0-or-later

//! A small vector used by the ferrofluid simulation.

/// A position or a direction in the screen plane.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec2 {
    /// Horizontal axis, positive to the right. The edges sit at ±aspect.
    pub x: f32,
    /// Vertical axis, positive up. The edges sit at ±1.
    pub y: f32,
}

impl Vec2 {
    /// A vector with the given components.
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Component-wise sum.
    #[must_use]
    pub const fn add(self, other: Self) -> Self {
        Self { x: self.x + other.x, y: self.y + other.y }
    }

    /// Component-wise difference.
    #[must_use]
    pub const fn sub(self, other: Self) -> Self {
        Self { x: self.x - other.x, y: self.y - other.y }
    }

    /// Scales every component by `factor`.
    #[must_use]
    pub const fn scale(self, factor: f32) -> Self {
        Self { x: self.x * factor, y: self.y * factor }
    }

    /// Dot product.
    #[must_use]
    pub const fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    /// Rotated a quarter turn. The field's sideways direction.
    #[must_use]
    pub const fn perp(self) -> Self {
        Self { x: -self.y, y: self.x }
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
        if length > 1.0e-6 { self.scale(1.0 / length) } else { Self::new(0.0, 0.0) }
    }
}
