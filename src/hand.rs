use glam::{Quat, Vec3};

//! Lightweight spring-damper finger articulation driven by tracked or controller-derived targets.
//! This is a procedural spring rig that also generates world-space finger-joint collision proxies.

pub const FINGER_COUNT: usize = 5;
pub const JOINTS_PER_FINGER: usize = 3;

#[derive(Clone, Copy, Debug)]
pub struct FingerJoint {
    pub angle: f32,
    pub angular_velocity: f32,
    pub target_angle: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub min_angle: f32,
    pub max_angle: f32,
}

impl Default for FingerJoint {
    fn default() -> Self {
        Self {
            angle: 0.0,
            angular_velocity: 0.0,
            target_angle: 0.0,
            stiffness: 95.0,
            damping: 17.0,
            min_angle: 0.0,
            max_angle: 1.45,
        }
    }
}

impl FingerJoint {
    pub fn set_target(&mut self, angle: f32) {
        if angle.is_finite() {
            self.target_angle = angle.clamp(self.min_angle, self.max_angle);
        }
    }

    fn step(&mut self, dt: f32) {
        let acceleration =
            self.stiffness * (self.target_angle - self.angle) - self.damping * self.angular_velocity;
        self.angular_velocity += acceleration * dt;
        self.angle += self.angular_velocity * dt;

        if self.angle < self.min_angle {
            self.angle = self.min_angle;
            self.angular_velocity = self.angular_velocity.max(0.0);
        } else if self.angle > self.max_angle {
            self.angle = self.max_angle;
            self.angular_velocity = self.angular_velocity.min(0.0);
        }
    }
}

#[derive(Clone, Debug)]
pub struct FingerHand {
    pub joints: [[FingerJoint; JOINTS_PER_FINGER]; FINGER_COUNT],
}

impl Default for FingerHand {
    fn default() -> Self {
        Self {
            joints: [[FingerJoint::default(); JOINTS_PER_FINGER]; FINGER_COUNT],
        }
    }
}

impl FingerHand {
    /// Set a normalized grip target. The thumb closes less than the other fingers.
    pub fn set_grip_target(&mut self, grip: f32) {
        if !grip.is_finite() {
            return;
        }
        let grip = grip.clamp(0.0, 1.0);
        for (finger_index, finger) in self.joints.iter_mut().enumerate() {
            let factor = if finger_index == 0 { 0.72 } else { 1.0 };
            for (joint_index, joint) in finger.iter_mut().enumerate() {
                let distal_factor = if joint_index == 2 { 0.78 } else { 1.0 };
                joint.set_target(1.35 * grip * factor * distal_factor);
            }
        }
    }

    /// Apply per-joint flexion targets from a hand-tracking runtime.
    pub fn set_joint_targets(&mut self, targets: [[f32; JOINTS_PER_FINGER]; FINGER_COUNT]) {
        for (finger, values) in self.joints.iter_mut().zip(targets) {
            for (joint, target) in finger.iter_mut().zip(values) {
                joint.set_target(target);
            }
        }
    }

    /// Stable semi-implicit spring integration. Large frame gaps are subdivided.
    pub fn step(&mut self, dt_seconds: f32) {
        if !dt_seconds.is_finite() || dt_seconds <= 0.0 {
            return;
        }
        let remaining = dt_seconds.min(0.1);
        let substeps = (remaining / (1.0 / 180.0)).ceil().max(1.0) as usize;
        let sub_dt = remaining / substeps as f32;
        for _ in 0..substeps {
            for finger in &mut self.joints {
                for joint in finger {
                    joint.step(sub_dt);
                }
            }
        }
    }

    /// Return four collision-proxy points per finger (base plus three joint/tip points).
    /// Hand-local geometry is transformed into world space using the tracked palm pose.
    pub fn collision_points(
        &self,
        palm_position: Vec3,
        palm_rotation: Quat,
    ) -> [[Vec3; JOINTS_PER_FINGER + 1]; FINGER_COUNT] {
        let rotation = if palm_rotation.is_finite() && palm_rotation.length_squared() > 1.0e-8 {
            palm_rotation.normalize()
        } else {
            Quat::IDENTITY
        };
        let angles = self.angles();
        let mut output = [[palm_position; JOINTS_PER_FINGER + 1]; FINGER_COUNT];

        for finger in 0..FINGER_COUNT {
            let is_thumb = finger == 0;
            let base = if is_thumb {
                Vec3::new(-0.040, -0.006, -0.010)
            } else {
                let spread = (finger as f32 - 2.5) * 0.016;
                Vec3::new(spread, 0.0, -0.010)
            };
            let base_direction = if is_thumb {
                Vec3::new(-0.62, 0.0, -0.78).normalize()
            } else {
                Vec3::NEG_Z
            };

            output[finger][0] = palm_position + rotation * base;
            let mut flexion = 0.0_f32;
            for joint in 0..JOINTS_PER_FINGER {
                flexion += angles[finger][joint].clamp(0.0, 1.45);
                let bend = Quat::from_rotation_x(flexion);
                let direction = rotation * (bend * base_direction);
                let segment_length = if is_thumb {
                    0.026
                } else {
                    0.031 - joint as f32 * 0.002
                };
                output[finger][joint + 1] =
                    output[finger][joint] + direction * segment_length;
            }
        }
        output
    }

    pub fn angles(&self) -> [[f32; JOINTS_PER_FINGER]; FINGER_COUNT] {
        std::array::from_fn(|finger| {
            std::array::from_fn(|joint| self.joints[finger][joint].angle)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingers_close_towards_grip_target() {
        let mut hand = FingerHand::default();
        hand.set_grip_target(1.0);
        for _ in 0..90 {
            hand.step(1.0 / 90.0);
        }
        let angles = hand.angles();
        assert!(angles[1][1] > 0.8);
        assert!(angles.iter().flatten().all(|angle| angle.is_finite()));
    }

    #[test]
    fn collision_points_are_finite_and_follow_the_palm_pose() {
        let mut hand = FingerHand::default();
        hand.set_grip_target(0.8);
        hand.step(1.0 / 90.0);
        let origin = Vec3::new(0.2, 1.1, -0.3);
        let points = hand.collision_points(origin, Quat::from_rotation_y(0.5));
        assert!(points.iter().flatten().all(|point| point.is_finite()));
        assert!((points[2][0] - origin).length() > 0.01);
        assert!((points[2][3] - points[2][0]).length() > 0.03);
    }

    #[test]
    fn invalid_time_step_does_not_corrupt_state() {
        let mut hand = FingerHand::default();
        hand.set_grip_target(0.8);
        hand.step(f32::NAN);
        assert!(hand.angles().iter().flatten().all(|angle| *angle == 0.0));
    }
}
