//! Orientation estimation

/// Orientation estimate (simplified)
#[derive(Debug, Clone, Copy, Default)]
pub struct OrientationEstimate {
    /// Roll angle in degrees
    pub roll: f32,
    /// Pitch angle in degrees
    pub pitch: f32,
    /// Yaw angle in degrees
    pub yaw: f32,
}

impl OrientationEstimate {
    /// Create new estimate
    pub fn new(roll: f32, pitch: f32, yaw: f32) -> Self {
        Self { roll, pitch, yaw }
    }

    /// Convert to quaternion (x, y, z, w)
    pub fn to_quaternion(&self) -> [f32; 4] {
        let roll = self.roll * core::f32::consts::PI / 180.0;
        let pitch = self.pitch * core::f32::consts::PI / 180.0;
        let yaw = self.yaw * core::f32::consts::PI / 180.0;

        let (sr, cr) = (libm::sinf(roll * 0.5), libm::cosf(roll * 0.5));
        let (sp, cp) = (libm::sinf(pitch * 0.5), libm::cosf(pitch * 0.5));
        let (sy, cy) = (libm::sinf(yaw * 0.5), libm::cosf(yaw * 0.5));

        [
            sr * cp * cy - cr * sp * sy,
            cr * sp * cy + sr * cp * sy,
            cr * cp * sy - sr * sp * cy,
            cr * cp * cy + sr * sp * sy,
        ]
    }

    /// Convert a quaternion (x, y, z, w) to Euler angles in degrees.
    pub fn from_quaternion(quat: [f32; 4]) -> Self {
        let [x, y, z, w] = quat;

        let sinr_cosp = 2.0 * (w * x + y * z);
        let cosr_cosp = 1.0 - 2.0 * (x * x + y * y);
        let roll = libm::atan2f(sinr_cosp, cosr_cosp);

        let sinp = 2.0 * (w * y - z * x);
        let pitch = if libm::fabsf(sinp) >= 1.0 {
            libm::copysignf(core::f32::consts::FRAC_PI_2, sinp)
        } else {
            libm::asinf(sinp)
        };

        let siny_cosp = 2.0 * (w * z + x * y);
        let cosy_cosp = 1.0 - 2.0 * (y * y + z * z);
        let yaw = libm::atan2f(siny_cosp, cosy_cosp);

        Self {
            roll: roll * 180.0 / core::f32::consts::PI,
            pitch: pitch * 180.0 / core::f32::consts::PI,
            yaw: yaw * 180.0 / core::f32::consts::PI,
        }
    }
}

/// Orientation estimator using accelerometer
pub struct OrientationEstimator {
    filter_alpha: f32,
    last_estimate: Option<OrientationEstimate>,
}

impl OrientationEstimator {
    /// Create new estimator
    pub fn new(filter_alpha: f32) -> Self {
        Self {
            filter_alpha: filter_alpha.clamp(0.0, 1.0),
            last_estimate: None,
        }
    }

    /// Estimate orientation from accelerometer data
    pub fn estimate(&mut self, accel: [i16; 3]) -> OrientationEstimate {
        let ax = accel[0] as f32 / 8192.0; // 2G range
        let ay = accel[1] as f32 / 8192.0;
        let az = accel[2] as f32 / 8192.0;

        // Calculate roll and pitch from accelerometer
        let pitch =
            libm::atan2f(ax, libm::sqrtf(ay * ay + az * az)) * 180.0 / core::f32::consts::PI;
        let roll = libm::atan2f(ay, libm::sqrtf(ax * ax + az * az)) * 180.0 / core::f32::consts::PI;
        let yaw = 0.0; // Cannot determine yaw from accelerometer alone

        let new_estimate = OrientationEstimate::new(roll, pitch, yaw);

        // Apply low-pass filter if we have a previous estimate
        if let Some(last) = self.last_estimate {
            let filtered = OrientationEstimate::new(
                last.roll + self.filter_alpha * (new_estimate.roll - last.roll),
                last.pitch + self.filter_alpha * (new_estimate.pitch - last.pitch),
                new_estimate.yaw, // No filtering for yaw
            );
            self.last_estimate = Some(filtered);
            filtered
        } else {
            self.last_estimate = Some(new_estimate);
            new_estimate
        }
    }

    /// Reset estimator
    pub fn reset(&mut self) {
        self.last_estimate = None;
    }
}

impl Default for OrientationEstimator {
    fn default() -> Self {
        Self::new(0.3)
    }
}

#[cfg(test)]
mod tests {
    use super::{OrientationEstimate, OrientationEstimator};

    fn assert_approx(value: f32, expected: f32, tolerance: f32) {
        let delta = (value - expected).abs();
        assert!(
            delta < tolerance,
            "value={value}, expected={expected}, tolerance={tolerance}, delta={delta}"
        );
    }

    #[test]
    fn quaternion_roundtrip_keeps_angles() {
        let input = OrientationEstimate::new(12.0, -18.0, 33.0);
        let q = input.to_quaternion();
        let output = OrientationEstimate::from_quaternion(q);

        assert_approx(output.roll, input.roll, 0.1);
        assert_approx(output.pitch, input.pitch, 0.1);
        assert_approx(output.yaw, input.yaw, 0.1);
    }

    #[test]
    fn estimator_filters_consecutive_samples() {
        let mut estimator = OrientationEstimator::new(0.5);
        let first = estimator.estimate([0, 0, 8192]);
        let second = estimator.estimate([8192, 0, 0]);

        // If filtering is active, the second pitch should be between first and raw target (~90).
        assert!(second.pitch > first.pitch);
        assert!(second.pitch < 90.0);
    }
}
