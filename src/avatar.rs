use glam::Vec3; use serde::{Deserialize,Serialize};
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash,Serialize,Deserialize)] pub struct BoneId(pub u16);
#[derive(Clone,Debug,Serialize,Deserialize)] pub struct Bone{pub id:BoneId,pub parent:Option<BoneId>,pub bind_local:Vec3,pub length:f32}
#[derive(Clone,Debug,Default,Serialize,Deserialize)] pub struct AvatarRig{pub bones:Vec<Bone>,pub head:Option<BoneId>,pub pelvis:Option<BoneId>,pub hands:[Option<BoneId>;2],pub feet:[Option<BoneId>;2]}
#[derive(Clone,Copy,Debug)] pub struct SegmentSolution{pub joint:Vec3,pub end:Vec3}
/// Two-bone IK uses avatar bind-pose lengths, not player proportions.
pub fn solve_two_bone(root:Vec3,target:Vec3,pole:Vec3,upper:f32,lower:f32)->Option<SegmentSolution>{if !upper.is_finite()||!lower.is_finite()||upper<=0.0||lower<=0.0{return None;}let delta=target-root;let raw=delta.length();if raw<1e-5{return None;}let d=raw.clamp((upper-lower).abs()+1e-4,upper+lower-1e-4);let dir=delta/raw;let pv=pole-root;let perp=(pv-dir*pv.dot(dir)).normalize_or_zero();if perp.length_squared()<1e-6{return None;}let along=(upper*upper+d*d-lower*lower)/(2.0*d);let h=(upper*upper-along*along).max(0.0).sqrt();Some(SegmentSolution{joint:root+dir*along+perp*h,end:root+dir*d})}
pub fn avatar_scale(bind_height:f32,requested_height:f32)->Option<f32>{(bind_height.is_finite()&&requested_height.is_finite()&&bind_height>0.01&&requested_height>0.01).then_some(requested_height/bind_height)}
#[cfg(test)]mod tests{use super::*;#[test]fn scale_is_avatar_relative(){assert_eq!(avatar_scale(2.0,1.0),Some(0.5));}#[test]fn ik_is_finite(){let s=solve_two_bone(Vec3::ZERO,Vec3::X,Vec3::Y,0.7,0.7).unwrap();assert!(s.joint.is_finite());}}


/// Target positions supplied by the tracking layer, in avatar/world metres.
#[derive(Clone, Copy, Debug)]
pub struct FullBodyTargets {
    pub pelvis: Vec3,
    pub chest: Vec3,
    pub head: Vec3,
    pub hands: [Vec3; 2],
    pub feet: [Vec3; 2],
    /// Pole directions point toward the preferred elbow bend.
    pub elbow_poles: [Vec3; 2],
    /// Pole directions point toward the preferred knee bend.
    pub knee_poles: [Vec3; 2],
}

/// Segment measurements taken from the avatar's bind pose.
#[derive(Clone, Copy, Debug)]
pub struct FullBodyLengths {
    pub upper_arm: f32,
    pub lower_arm: f32,
    pub upper_leg: f32,
    pub lower_leg: f32,
    pub shoulder_width: f32,
    pub hip_width: f32,
}

/// Procedural limb targets for a tracked humanoid rig.
#[derive(Clone, Copy, Debug)]
pub struct FullBodyPose {
    pub pelvis: Vec3,
    pub chest: Vec3,
    pub head: Vec3,
    pub shoulders: [Vec3; 2],
    pub hips: [Vec3; 2],
    pub elbows: [Vec3; 2],
    pub wrists: [Vec3; 2],
    pub knees: [Vec3; 2],
    pub ankles: [Vec3; 2],
}

/// Solve both arm chains and both leg chains using avatar-specific segment lengths.
/// Index 0 is left; index 1 is right. Left/right offsets use the avatar's local X axis.
pub fn solve_full_body(
    targets: FullBodyTargets,
    lengths: FullBodyLengths,
) -> Option<FullBodyPose> {
    let scalar_lengths = [
        lengths.upper_arm,
        lengths.lower_arm,
        lengths.upper_leg,
        lengths.lower_leg,
        lengths.shoulder_width,
        lengths.hip_width,
    ];
    if scalar_lengths.iter().any(|value| !value.is_finite() || *value <= 0.0)
        || !targets.pelvis.is_finite()
        || !targets.chest.is_finite()
        || !targets.head.is_finite()
        || targets.hands.iter().any(|value| !value.is_finite())
        || targets.feet.iter().any(|value| !value.is_finite())
        || targets.elbow_poles.iter().any(|value| !value.is_finite())
        || targets.knee_poles.iter().any(|value| !value.is_finite())
    {
        return None;
    }

    let shoulders = [
        targets.chest + Vec3::new(-lengths.shoulder_width * 0.5, 0.0, 0.0),
        targets.chest + Vec3::new(lengths.shoulder_width * 0.5, 0.0, 0.0),
    ];
    let hips = [
        targets.pelvis + Vec3::new(-lengths.hip_width * 0.5, 0.0, 0.0),
        targets.pelvis + Vec3::new(lengths.hip_width * 0.5, 0.0, 0.0),
    ];

    let left_arm = solve_two_bone(
        shoulders[0], targets.hands[0], targets.elbow_poles[0],
        lengths.upper_arm, lengths.lower_arm,
    )?;
    let right_arm = solve_two_bone(
        shoulders[1], targets.hands[1], targets.elbow_poles[1],
        lengths.upper_arm, lengths.lower_arm,
    )?;
    let left_leg = solve_two_bone(
        hips[0], targets.feet[0], targets.knee_poles[0],
        lengths.upper_leg, lengths.lower_leg,
    )?;
    let right_leg = solve_two_bone(
        hips[1], targets.feet[1], targets.knee_poles[1],
        lengths.upper_leg, lengths.lower_leg,
    )?;

    Some(FullBodyPose {
        pelvis: targets.pelvis,
        chest: targets.chest,
        head: targets.head,
        shoulders,
        hips,
        elbows: [left_arm.joint, right_arm.joint],
        wrists: [left_arm.end, right_arm.end],
        knees: [left_leg.joint, right_leg.joint],
        ankles: [left_leg.end, right_leg.end],
    })
}

#[cfg(test)]
mod full_body_tests {
    use super::*;

    #[test]
    fn solves_both_arm_and_leg_chains_from_avatar_lengths() {
        let targets = FullBodyTargets {
            pelvis: Vec3::new(0.0, 0.95, 0.0),
            chest: Vec3::new(0.0, 1.35, 0.0),
            head: Vec3::new(0.0, 1.65, 0.0),
            hands: [
                Vec3::new(-0.65, 1.2, 0.15),
                Vec3::new(0.65, 1.2, 0.15),
            ],
            feet: [
                Vec3::new(-0.12, 0.08, 0.05),
                Vec3::new(0.12, 0.08, 0.05),
            ],
            elbow_poles: [
                Vec3::new(-0.4, 1.25, 0.5),
                Vec3::new(0.4, 1.25, 0.5),
            ],
            knee_poles: [
                Vec3::new(-0.15, 0.55, 0.3),
                Vec3::new(0.15, 0.55, 0.3),
            ],
        };
        let lengths = FullBodyLengths {
            upper_arm: 0.31,
            lower_arm: 0.29,
            upper_leg: 0.46,
            lower_leg: 0.44,
            shoulder_width: 0.38,
            hip_width: 0.26,
        };
        let pose = solve_full_body(targets, lengths).unwrap();
        assert!(pose.elbows.iter().all(|v| v.is_finite()));
        assert!(pose.knees.iter().all(|v| v.is_finite()));
        assert!((pose.wrists[0] - targets.hands[0]).length() < 0.01);
        assert!((pose.ankles[1] - targets.feet[1]).length() < 0.01);
    }

    #[test]
    fn rejects_invalid_avatar_segment_lengths() {
        let targets = FullBodyTargets {
            pelvis: Vec3::ZERO,
            chest: Vec3::Y,
            head: Vec3::Y * 1.5,
            hands: [Vec3::X, -Vec3::X],
            feet: [Vec3::ZERO, Vec3::ZERO],
            elbow_poles: [Vec3::Y, Vec3::Y],
            knee_poles: [Vec3::Y, Vec3::Y],
        };
        let lengths = FullBodyLengths {
            upper_arm: f32::NAN,
            lower_arm: 0.3,
            upper_leg: 0.4,
            lower_leg: 0.4,
            shoulder_width: 0.4,
            hip_width: 0.25,
        };
        assert!(solve_full_body(targets, lengths).is_none());
    }
}
