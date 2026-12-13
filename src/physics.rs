//! Rapier-backed rigid-body world for generic interactable props and scene collision.

use rapier3d::{
    control::{CharacterLength, KinematicCharacterController},
    prelude::{
        BroadPhaseBvh, Capsule, CCDSolver, ColliderBuilder, ColliderSet, ImpulseJointSet,
        IntegrationParameters, IslandManager, Isometry, MultibodyJointSet, NarrowPhase,
        PhysicsPipeline, Point, QueryFilter, Real, RigidBodyBuilder, RigidBodyHandle,
        RigidBodySet, Vector,
    },
};

/// The character-controller movement result for one requested player displacement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterMove {
    pub translation: glam::Vec3,
    pub grounded: bool,
    pub sliding_down_slope: bool,
}

/// A pose copied out of Rapier into the engine's glam coordinate types.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsPose {
    pub translation: glam::Vec3,
    pub rotation: glam::Quat,
}

/// Owns the Rapier simulation structures. Create once and step at a fixed rate.
pub struct PhysicsWorld {
    pipeline: PhysicsPipeline,
    gravity: Vector<Real>,
    integration: IntegrationParameters,
    islands: IslandManager,
    broad_phase: BroadPhaseBvh,
    narrow_phase: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    ccd_solver: CCDSolver,
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl PhysicsWorld {
    pub fn new() -> Self {
        let mut integration = IntegrationParameters::default();
        integration.dt = 1.0 / 90.0;

        Self {
            pipeline: PhysicsPipeline::new(),
            gravity: Vector::new(0.0, -9.81, 0.0),
            integration,
            islands: IslandManager::new(),
            broad_phase: BroadPhaseBvh::new(),
            narrow_phase: NarrowPhase::new(),
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            ccd_solver: CCDSolver::new(),
        }
    }

    /// Add a fixed cuboid collider centered at the given world-space position.
    pub fn add_static_box(
        &mut self,
        center: glam::Vec3,
        half_extents: glam::Vec3,
        friction: f32,
    ) -> RigidBodyHandle {
        let body = self.bodies.insert(
            RigidBodyBuilder::fixed()
                .translation(Vector::new(center.x, center.y, center.z))
                .build(),
        );
        let collider = ColliderBuilder::cuboid(
            half_extents.x.max(0.001),
            half_extents.y.max(0.001),
            half_extents.z.max(0.001),
        )
        .friction(friction.max(0.0))
        .build();
        self.colliders
            .insert_with_parent(collider, body, &mut self.bodies);
        body
    }

    /// Add a dynamic cuboid for a generic movable prop.
    pub fn add_dynamic_box(
        &mut self,
        center: glam::Vec3,
        half_extents: glam::Vec3,
        mass: f32,
        friction: f32,
        restitution: f32,
    ) -> RigidBodyHandle {
        let body = self.bodies.insert(
            RigidBodyBuilder::dynamic()
                .translation(Vector::new(center.x, center.y, center.z))
                .ccd_enabled(true)
                .build(),
        );
        let collider = ColliderBuilder::cuboid(
            half_extents.x.max(0.001),
            half_extents.y.max(0.001),
            half_extents.z.max(0.001),
        )
        .density(mass.max(0.001))
        .friction(friction.max(0.0))
        .restitution(restitution.clamp(0.0, 1.0))
        .build();
        self.colliders
            .insert_with_parent(collider, body, &mut self.bodies);
        body
    }

    /// Add a kinematic collision sphere used by tracked finger joints.
    pub fn add_kinematic_ball(
        &mut self,
        position: glam::Vec3,
        radius: f32,
    ) -> RigidBodyHandle {
        let position = if position.is_finite() {
            position
        } else {
            glam::Vec3::new(0.0, -100.0, 0.0)
        };
        let body = self.bodies.insert(
            RigidBodyBuilder::kinematic_position_based()
                .translation(Vector::new(position.x, position.y, position.z))
                .build(),
        );
        let collider = ColliderBuilder::ball(radius.max(0.002))
            .friction(0.4)
            .restitution(0.0)
            .build();
        self.colliders.insert_with_parent(collider, body, &mut self.bodies);
        body
    }

    /// Add a dynamic ball, useful for verifying that the simulation is stepping.
    pub fn add_dynamic_ball(
        &mut self,
        center: glam::Vec3,
        radius: f32,
        density: f32,
        restitution: f32,
    ) -> RigidBodyHandle {
        let body = self.bodies.insert(
            RigidBodyBuilder::dynamic()
                .translation(Vector::new(center.x, center.y, center.z))
                .ccd_enabled(true)
                .build(),
        );
        let collider = ColliderBuilder::ball(radius.max(0.001))
            .density(density.max(0.001))
            .restitution(restitution.clamp(0.0, 1.0))
            .build();
        self.colliders
            .insert_with_parent(collider, body, &mut self.bodies);
        body
    }

    /// Advance the simulation. Call this from a fixed-timestep accumulator.
    pub fn step(&mut self, dt_seconds: f32) {
        if !dt_seconds.is_finite() || dt_seconds <= 0.0 {
            return;
        }
        self.integration.dt = dt_seconds.clamp(1.0 / 240.0, 1.0 / 30.0);
        self.pipeline.step(
            &self.gravity,
            &self.integration,
            &mut self.islands,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            &mut self.ccd_solver,
            &(),
            &(),
        );
    }

    /// Resolve a player capsule against the latest physics scene using Rapier's
    /// kinematic character controller (wall sliding, slope rules, ground snap).
    pub fn move_player_capsule(
        &self,
        position: glam::Vec3,
        radius: f32,
        half_height: f32,
        desired_translation: glam::Vec3,
        dt_seconds: f32,
    ) -> Option<CharacterMove> {
        if !position.is_finite()
            || !desired_translation.is_finite()
            || !radius.is_finite()
            || !half_height.is_finite()
            || !dt_seconds.is_finite()
            || radius <= 0.0
            || half_height <= 0.0
            || dt_seconds <= 0.0
        {
            return None;
        }

        let shape = Capsule::new_y(half_height, radius);
        let character_position = Isometry::translation(position.x, position.y, position.z);
        let controller = KinematicCharacterController {
            up: Vector::y_axis(),
            offset: CharacterLength::Absolute(0.015),
            slide: true,
            max_slope_climb_angle: 50.0_f32.to_radians(),
            min_slope_slide_angle: 55.0_f32.to_radians(),
            snap_to_ground: Some(CharacterLength::Absolute(0.08)),
            ..Default::default()
        };

        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default(),
        );
        let movement = controller.move_shape(
            dt_seconds.clamp(1.0 / 240.0, 1.0 / 30.0),
            &query_pipeline,
            &shape,
            &character_position,
            Vector::new(
                desired_translation.x,
                desired_translation.y,
                desired_translation.z,
            ),
            |_| {},
        );

        Some(CharacterMove {
            translation: glam::Vec3::new(
                movement.translation.x,
                movement.translation.y,
                movement.translation.z,
            ),
            grounded: movement.grounded,
            sliding_down_slope: movement.is_sliding_down_slope,
        })
    }

    /// Find the nearest non-sensor scene surface within a hand-contact radius.
    /// Returns a world-space contact point suitable for the climbing anchor solver.
    pub fn closest_surface_contact(
        &self,
        position: glam::Vec3,
        max_distance: f32,
    ) -> Option<glam::Vec3> {
        if !position.is_finite() || !max_distance.is_finite() || max_distance <= 0.0 {
            return None;
        }
        let queries = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default(),
        );
        let point = Point::new(position.x, position.y, position.z);
        let (_, projection) = queries.project_point(&point, max_distance, false)?;
        Some(glam::Vec3::new(
            projection.point.x,
            projection.point.y,
            projection.point.z,
        ))
    }

    /// Move a held dynamic prop directly to its hand-relative pose before the next simulation step.
    pub fn set_translation(&mut self, handle: RigidBodyHandle, position: glam::Vec3) -> bool {
        if !position.is_finite() {
            return false;
        }
        let Some(body) = self.bodies.get_mut(handle) else {
            return false;
        };
        body.set_translation(Vector::new(position.x, position.y, position.z), true);
        true
    }

    /// Set the next kinematic pose for tracked collision proxies.
    /// Rapier computes their velocity from the current and next transforms.
    pub fn set_kinematic_translation(
        &mut self,
        handle: RigidBodyHandle,
        position: glam::Vec3,
    ) -> bool {
        if !position.is_finite() {
            return false;
        }
        let Some(body) = self.bodies.get_mut(handle) else {
            return false;
        };
        body.set_next_kinematic_position(Isometry::translation(position.x, position.y, position.z));
        true
    }

    pub fn set_linear_velocity(&mut self, handle: RigidBodyHandle, velocity: glam::Vec3) -> bool {
        let Some(body) = self.bodies.get_mut(handle) else {
            return false;
        };
        if !velocity.is_finite() {
            return false;
        }
        body.set_linvel(Vector::new(velocity.x, velocity.y, velocity.z), true);
        true
    }

    pub fn apply_impulse(&mut self, handle: RigidBodyHandle, impulse: glam::Vec3) -> bool {
        let Some(body) = self.bodies.get_mut(handle) else {
            return false;
        };
        if !impulse.is_finite() {
            return false;
        }
        body.apply_impulse(Vector::new(impulse.x, impulse.y, impulse.z), true);
        true
    }

    pub fn pose(&self, handle: RigidBodyHandle) -> Option<PhysicsPose> {
        let body = self.bodies.get(handle)?;
        let p = body.translation();
        let q = body.rotation().quaternion();
        Some(PhysicsPose {
            translation: glam::Vec3::new(p.x, p.y, p.z),
            rotation: glam::Quat::from_xyzw(q.i, q.j, q.k, q.w).normalize(),
        })
    }

    pub fn linear_velocity(&self, handle: RigidBodyHandle) -> Option<glam::Vec3> {
        let velocity = self.bodies.get(handle)?.linvel();
        Some(glam::Vec3::new(velocity.x, velocity.y, velocity.z))
    }

    pub fn remove_body(&mut self, handle: RigidBodyHandle) -> bool {
        self.bodies
            .remove(
                handle,
                &mut self.islands,
                &mut self.colliders,
                &mut self.impulse_joints,
                &mut self.multibody_joints,
                true,
            )
            .is_some()
    }

    pub fn collider_count(&self) -> usize {
        self.colliders.len()
    }

    pub fn body_count(&self) -> usize {
        self.bodies.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_body_falls_under_gravity() {
        let mut world = PhysicsWorld::new();
        world.add_static_box(
            glam::Vec3::new(0.0, -0.1, 0.0),
            glam::Vec3::new(5.0, 0.1, 5.0),
            0.8,
        );
        let ball = world.add_dynamic_ball(glam::Vec3::new(0.0, 2.0, 0.0), 0.15, 1.0, 0.0);
        let start = world.pose(ball).unwrap().translation.y;

        for _ in 0..90 {
            world.step(1.0 / 90.0);
        }

        let end = world.pose(ball).unwrap().translation.y;
        assert!(end < start);
        assert!(end.is_finite());
    }

    #[test]
    fn capsule_controller_slides_to_a_stop_at_a_wall() {
        let mut world = PhysicsWorld::new();
        world.add_static_box(
            glam::Vec3::new(0.0, -0.1, 0.0),
            glam::Vec3::new(5.0, 0.1, 5.0),
            0.8,
        );
        world.add_static_box(
            glam::Vec3::new(1.0, 1.0, 0.0),
            glam::Vec3::new(0.1, 1.0, 1.0),
            0.8,
        );
        world.step(1.0 / 90.0);

        let moved = world.move_player_capsule(
            glam::Vec3::new(0.0, 0.8, 0.0),
            0.2,
            0.6,
            glam::Vec3::new(2.0, 0.0, 0.0),
            1.0 / 90.0,
        ).unwrap();

        assert!(moved.translation.x < 2.0);
        assert!(moved.translation.x >= 0.0);
    }

    #[test]
    fn finds_nearby_climbing_surface_contact() {
        let mut world = PhysicsWorld::new();
        world.add_static_box(
            glam::Vec3::new(1.0, 1.0, 0.0),
            glam::Vec3::new(0.1, 1.0, 1.0),
            0.8,
        );
        world.step(1.0 / 90.0);

        let contact = world.closest_surface_contact(
            glam::Vec3::new(0.85, 1.0, 0.0),
            0.2,
        ).unwrap();
        assert!((contact.x - 0.9).abs() < 0.02);
    }

    #[test]
    fn kinematic_finger_proxy_moves_to_tracked_joint_position() {
        let mut world = PhysicsWorld::new();
        let finger = world.add_kinematic_ball(glam::Vec3::new(0.0, -10.0, 0.0), 0.012);
        let target = glam::Vec3::new(0.25, 1.2, -0.4);
        assert!(world.set_kinematic_translation(finger, target));
        world.step(1.0 / 90.0);
        let pose = world.pose(finger).unwrap();
        assert!((pose.translation - target).length() < 1.0e-4);
    }

    #[test]
    fn rejects_non_finite_impulses() {
        let mut world = PhysicsWorld::new();
        let body = world.add_dynamic_ball(glam::Vec3::ZERO, 0.2, 1.0, 0.0);
        assert!(!world.apply_impulse(body, glam::Vec3::splat(f32::NAN)));
    }
}
