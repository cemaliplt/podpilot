//! Small fixed-size vector helpers shared by the motion engine and the cursor mapping.
#![expect(
    clippy::arithmetic_side_effects,
    reason = "sensor float maths: inputs are bounded sensor readings and small fixed steps"
)]

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    #[must_use]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    #[must_use]
    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    #[must_use]
    pub fn cross(self, other: Self) -> Self {
        Self {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }

    #[must_use]
    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }

    #[must_use]
    pub fn sub(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
            z: self.z - other.z,
        }
    }

    #[must_use]
    pub fn scale(self, k: f64) -> Self {
        Self {
            x: self.x * k,
            y: self.y * k,
            z: self.z * k,
        }
    }

    #[must_use]
    pub fn normalized(self) -> Self {
        let len = self.len();
        if len > 1.0e-9 {
            self.scale(1.0 / len)
        } else {
            self
        }
    }

    /// Component of `self` perpendicular to `axis`, which must be a unit vector.
    #[must_use]
    pub fn reject(self, axis: Self) -> Self {
        self.sub(axis.scale(self.dot(axis)))
    }
}

impl std::ops::Add for Vec3 {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
            z: self.z + other.z,
        }
    }
}
