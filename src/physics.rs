//! Rapier-backed rigid-body world for generic interactable props and scene collision.

use rapier3d::prelude::{
    vector, BroadPhaseMultiSap, CCDSolver, ColliderBuilder, ColliderHandle, ColliderSet,
    ImpulseJointSet, IntegrationParameters, IslandManager, MultibodyJointSet, NarrowPhase,
    PhysicsPipeline, Real, RigidBodyBuilder, RigidBodyHandle, RigidBodySet, Vector,
};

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
    broad_phase: BroadPhaseMultiSap,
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
            broad_phase: BroadPhaseMultiSap::new(),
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
            None,
            &(),
            &(),
        );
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
    fn rejects_non_finite_impulses() {
        let mut world = PhysicsWorld::new();
        let body = world.add_dynamic_ball(glam::Vec3::ZERO, 0.2, 1.0, 0.0);
        assert!(!world.apply_impulse(body, glam::Vec3::splat(f32::NAN)));
    }
}
