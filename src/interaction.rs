use glam::{Quat, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RigidPose {
    pub position: Vec3,
    pub rotation: Quat,
}

impl Default for RigidPose {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrabState {
    Free,
    Held { hand: u8 },
}

/// Generic, non-weapon physics prop attachment state.
#[derive(Clone, Copy, Debug)]
pub struct Grabbable {
    pub state: GrabState,
    /// Object pose expressed relative to the gripping hand pose.
    pub local_grip: RigidPose,
    pub pose: RigidPose,
    pub linear_velocity: Vec3,
    pub angular_velocity: Vec3,
}

impl Grabbable {
    pub fn new(pose: RigidPose) -> Self {
        Self {
            state: GrabState::Free,
            local_grip: RigidPose::default(),
            pose,
            linear_velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
        }
    }

    /// Attach to a hand while preserving the object's current world-space pose.
    pub fn grab(&mut self, hand: u8, hand_pose: RigidPose) -> bool {
        if hand > 1 || self.state != GrabState::Free || !pose_is_finite(hand_pose)
            || !pose_is_finite(self.pose)
        {
            return false;
        }

        let inverse_hand_rotation = hand_pose.rotation.inverse();
        self.local_grip = RigidPose {
            position: inverse_hand_rotation * (self.pose.position - hand_pose.position),
            rotation: inverse_hand_rotation * self.pose.rotation,
        };
        self.state = GrabState::Held { hand };
        self.linear_velocity = Vec3::ZERO;
        self.angular_velocity = Vec3::ZERO;
        true
    }

    pub fn update_held(&mut self, hand_pose: RigidPose) {
        if !matches!(self.state, GrabState::Held { .. }) || !pose_is_finite(hand_pose) {
            return;
        }

        self.pose = RigidPose {
            position: hand_pose.position + hand_pose.rotation * self.local_grip.position,
            rotation: (hand_pose.rotation * self.local_grip.rotation).normalize(),
        };
    }

    /// Release with bounded finite velocities so a bad tracking frame cannot launch a prop.
    pub fn release(&mut self, linear: Vec3, angular: Vec3) -> bool {
        if self.state == GrabState::Free {
            return false;
        }

        self.state = GrabState::Free;
        self.linear_velocity = if linear.is_finite() {
            linear.clamp_length_max(8.0)
        } else {
            Vec3::ZERO
        };
        self.angular_velocity = if angular.is_finite() {
            angular.clamp_length_max(20.0)
        } else {
            Vec3::ZERO
        };
        true
    }
}

fn pose_is_finite(pose: RigidPose) -> bool {
    pose.position.is_finite()
        && pose.rotation.is_finite()
        && pose.rotation.length_squared() > 1.0e-8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grab_preserves_the_object_hand_offset() {
        let mut prop = Grabbable::new(RigidPose {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
        });
        let hand = RigidPose {
            position: Vec3::new(0.5, 2.0, 3.0),
            rotation: Quat::IDENTITY,
        };

        assert!(prop.grab(0, hand));
        assert_eq!(prop.pose.position, Vec3::new(1.0, 2.0, 3.0));

        prop.update_held(RigidPose {
            position: Vec3::new(0.75, 2.0, 3.0),
            rotation: Quat::IDENTITY,
        });
        assert!((prop.pose.position - Vec3::new(1.25, 2.0, 3.0)).length() < 1.0e-5);
    }

    #[test]
    fn held_prop_follows_hand_rotation() {
        let mut prop = Grabbable::new(RigidPose {
            position: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
        });
        assert!(prop.grab(1, RigidPose::default()));

        prop.update_held(RigidPose {
            position: Vec3::ZERO,
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        });
        assert!((prop.pose.position - Vec3::new(0.0, 0.0, -1.0)).length() < 1.0e-4);
    }

    #[test]
    fn rejects_invalid_hand_and_bounds_release_velocity() {
        let mut prop = Grabbable::new(RigidPose::default());
        assert!(!prop.grab(2, RigidPose::default()));
        assert!(prop.grab(0, RigidPose::default()));
        assert!(prop.release(Vec3::splat(100.0), Vec3::splat(100.0)));
        assert!((prop.linear_velocity.length() - 8.0).abs() < 1.0e-4);
        assert!((prop.angular_velocity.length() - 20.0).abs() < 1.0e-4);
    }
}
