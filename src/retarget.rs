//! Semantic humanoid-bone mapping and avatar-relative IK measurements.
//!
//! FBX naming is not standardized. This module maps common Mixamo, Blender, and
//! HumanIK-style labels to a small semantic rig, then measures the user's actual bind pose.

use crate::{
    asset::{FbxAsset, FbxSkeletonNode},
    avatar::{FullBodyLengths, FullBodyPose},
};
use glam::Vec3;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HumanoidBone {
    Hips,
    Spine,
    Chest,
    Neck,
    Head,
    LeftShoulder,
    LeftUpperArm,
    LeftLowerArm,
    LeftHand,
    RightShoulder,
    RightUpperArm,
    RightLowerArm,
    RightHand,
    LeftUpperLeg,
    LeftLowerLeg,
    LeftFoot,
    RightUpperLeg,
    RightLowerLeg,
    RightFoot,
}

impl HumanoidBone {
    const ALL: [Self; 19] = [
        Self::Hips, Self::Spine, Self::Chest, Self::Neck, Self::Head,
        Self::LeftShoulder, Self::LeftUpperArm, Self::LeftLowerArm, Self::LeftHand,
        Self::RightShoulder, Self::RightUpperArm, Self::RightLowerArm, Self::RightHand,
        Self::LeftUpperLeg, Self::LeftLowerLeg, Self::LeftFoot,
        Self::RightUpperLeg, Self::RightLowerLeg, Self::RightFoot,
    ];

    fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::Hips => &["hips", "pelvis", "rootjoint", "bip001pelvis"],
            Self::Spine => &["spine", "spine1", "lowerback"],
            Self::Chest => &["chest", "spine2", "spine3", "upperchest"],
            Self::Neck => &["neck", "neck1"],
            Self::Head => &["head", "headend"],
            Self::LeftShoulder => &["leftshoulder", "shoulderl", "lshoulder"],
            Self::LeftUpperArm => &["leftarm", "leftupperarm", "upperarml", "luparm"],
            Self::LeftLowerArm => &["leftforearm", "leftlowerarm", "forearml", "llowarm"],
            Self::LeftHand => &["lefthand", "handl", "lhand"],
            Self::RightShoulder => &["rightshoulder", "shoulderr", "rshoulder"],
            Self::RightUpperArm => &["rightarm", "rightupperarm", "upperarmr", "ruparm"],
            Self::RightLowerArm => &["rightforearm", "rightlowerarm", "forearmr", "rlowarm"],
            Self::RightHand => &["righthand", "handr", "rhand"],
            Self::LeftUpperLeg => &["leftupleg", "leftthigh", "thighl", "lupleg"],
            Self::LeftLowerLeg => &["leftleg", "leftcalf", "calfl", "llowleg"],
            Self::LeftFoot => &["leftfoot", "footl", "lfoot"],
            Self::RightUpperLeg => &["rightupleg", "rightthigh", "thighr", "rupleg"],
            Self::RightLowerLeg => &["rightleg", "rightcalf", "calfr", "rlowleg"],
            Self::RightFoot => &["rightfoot", "footr", "rfoot"],
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AvatarRetargetMap {
    pub bindings: HashMap<HumanoidBone, usize>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RetargetedJoint {
    pub bone: HumanoidBone,
    pub node_index: usize,
    pub world_position: Vec3,
}

/// Map names to semantic bones without guessing from arbitrary node ordering.
/// Non-bone nodes may act as fallback only when they carry one of the canonical names.
pub fn map_avatar(asset: &FbxAsset) -> AvatarRetargetMap {
    let mut candidates: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, node) in asset.skeleton.iter().enumerate() {
        let key = normalize_bone_name(&node.name);
        if !key.is_empty() {
            candidates.entry(key).or_default().push(index);
        }
    }

    let mut result = AvatarRetargetMap::default();
    for semantic in HumanoidBone::ALL {
        let found = semantic.aliases().iter().find_map(|alias| {
            candidates.get(*alias).and_then(|indices| indices.first().copied())
        });
        if let Some(index) = found {
            result.bindings.insert(semantic, index);
        } else if matches!(semantic,
            HumanoidBone::Hips | HumanoidBone::Head |
            HumanoidBone::LeftUpperArm | HumanoidBone::LeftLowerArm | HumanoidBone::LeftHand |
            HumanoidBone::RightUpperArm | HumanoidBone::RightLowerArm | HumanoidBone::RightHand |
            HumanoidBone::LeftUpperLeg | HumanoidBone::LeftLowerLeg | HumanoidBone::LeftFoot |
            HumanoidBone::RightUpperLeg | HumanoidBone::RightLowerLeg | HumanoidBone::RightFoot
        ) {
            result.warnings.push(format!("Missing humanoid bone: {semantic:?}"));
        }
    }
    result
}

pub fn normalize_bone_name(name: &str) -> String {
    let mut token = name
        .rsplit([':', '|', '/'])
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase()
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect::<String>();

    for prefix in ["mixamorig", "armature", "skeleton", "bip001"] {
        if token.starts_with(prefix) && token.len() > prefix.len() {
            token = token[prefix.len()..].to_owned();
        }
    }

    // Common left/right suffix forms used by Blender and game rigs.
    if let Some(stripped) = token.strip_suffix("_l") {
        token = format!("left{stripped}");
    } else if let Some(stripped) = token.strip_suffix("_r") {
        token = format!("right{stripped}");
    }
    token
}

impl AvatarRetargetMap {
    pub fn bind_pose_lengths(&self, asset: &FbxAsset) -> Option<FullBodyLengths> {
        let position = |bone: HumanoidBone| -> Option<Vec3> {
            let index = *self.bindings.get(&bone)?;
            let node = asset.skeleton.get(index)?;
            matrix_translation(node)
        };

        let left_upper_arm = position(HumanoidBone::LeftUpperArm)?;
        let left_lower_arm = position(HumanoidBone::LeftLowerArm)?;
        let left_hand = position(HumanoidBone::LeftHand)?;
        let right_upper_arm = position(HumanoidBone::RightUpperArm)?;
        let right_lower_arm = position(HumanoidBone::RightLowerArm)?;
        let right_hand = position(HumanoidBone::RightHand)?;
        let left_upper_leg = position(HumanoidBone::LeftUpperLeg)?;
        let left_lower_leg = position(HumanoidBone::LeftLowerLeg)?;
        let left_foot = position(HumanoidBone::LeftFoot)?;
        let right_upper_leg = position(HumanoidBone::RightUpperLeg)?;
        let right_lower_leg = position(HumanoidBone::RightLowerLeg)?;
        let right_foot = position(HumanoidBone::RightFoot)?;

        let upper_arm = mean_length(
            left_upper_arm.distance(left_lower_arm),
            right_upper_arm.distance(right_lower_arm),
        )?;
        let lower_arm = mean_length(
            left_lower_arm.distance(left_hand),
            right_lower_arm.distance(right_hand),
        )?;
        let upper_leg = mean_length(
            left_upper_leg.distance(left_lower_leg),
            right_upper_leg.distance(right_lower_leg),
        )?;
        let lower_leg = mean_length(
            left_lower_leg.distance(left_foot),
            right_lower_leg.distance(right_foot),
        )?;
        let shoulder_width = match (
            position(HumanoidBone::LeftShoulder),
            position(HumanoidBone::RightShoulder),
        ) {
            (Some(left), Some(right)) => left.distance(right),
            _ => left_upper_arm.distance(right_upper_arm),
        };
        let hip_width = left_upper_leg.distance(right_upper_leg);

        Some(FullBodyLengths {
            upper_arm,
            lower_arm,
            upper_leg,
            lower_leg,
            shoulder_width,
            hip_width,
        })
    }

    /// Convert a solver output into semantic joint targets for a skinned avatar.
    /// The caller applies these to its animation/skin palette after bind-pose correction.
    pub fn retarget_pose(
        &self,
        pose: FullBodyPose,
        asset: &FbxAsset,
    ) -> Vec<RetargetedJoint> {
        let targets = [
            (HumanoidBone::Hips, pose.pelvis),
            (HumanoidBone::Chest, pose.chest),
            (HumanoidBone::Head, pose.head),
            (HumanoidBone::LeftShoulder, pose.shoulders[0]),
            (HumanoidBone::RightShoulder, pose.shoulders[1]),
            (HumanoidBone::LeftLowerArm, pose.elbows[0]),
            (HumanoidBone::RightLowerArm, pose.elbows[1]),
            (HumanoidBone::LeftHand, pose.wrists[0]),
            (HumanoidBone::RightHand, pose.wrists[1]),
            (HumanoidBone::LeftUpperLeg, pose.hips[0]),
            (HumanoidBone::RightUpperLeg, pose.hips[1]),
            (HumanoidBone::LeftLowerLeg, pose.knees[0]),
            (HumanoidBone::RightLowerLeg, pose.knees[1]),
            (HumanoidBone::LeftFoot, pose.ankles[0]),
            (HumanoidBone::RightFoot, pose.ankles[1]),
        ];

        targets
            .into_iter()
            .filter_map(|(bone, world_position)| {
                let node_index = *self.bindings.get(&bone)?;
                asset.skeleton.get(node_index)?;
                world_position.is_finite().then_some(RetargetedJoint {
                    bone,
                    node_index,
                    world_position,
                })
            })
            .collect()
    }

    pub fn mapped_bone_count(&self) -> usize {
        self.bindings.len()
    }
}

fn mean_length(left: f32, right: f32) -> Option<f32> {
    if !left.is_finite() || !right.is_finite() || left <= 0.001 || right <= 0.001 {
        return None;
    }
    Some((left + right) * 0.5)
}

fn matrix_translation(node: &FbxSkeletonNode) -> Option<Vec3> {
    let translation = node.world_transform.columns[3];
    let position = Vec3::new(translation[0], translation[1], translation[2]);
    position.is_finite().then_some(position)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::{FbxAssetSummary, FbxMatrix3x4};

    fn node(name: &str, x: f32, y: f32, z: f32) -> FbxSkeletonNode {
        let mut transform = FbxMatrix3x4::default();
        transform.columns[3] = [x, y, z];
        FbxSkeletonNode {
            name: name.to_owned(),
            is_bone: true,
            world_transform: transform,
            ..Default::default()
        }
    }

    #[test]
    fn normalizes_mixamo_and_side_suffix_names() {
        assert_eq!(normalize_bone_name("mixamorig:LeftArm"), "leftarm");
        assert_eq!(normalize_bone_name("Armature|upper_arm.L"), "upperarml");
        assert_eq!(normalize_bone_name("mixamorig:RightForeArm"), "rightforearm");
    }

    #[test]
    fn maps_known_humanoid_names() {
        let mut asset = FbxAsset {
            summary: FbxAssetSummary::default(),
            skeleton: vec![
                node("mixamorig:Hips", 0.0, 1.0, 0.0),
                node("mixamorig:Head", 0.0, 1.7, 0.0),
                node("mixamorig:LeftArm", -0.2, 1.4, 0.0),
                node("mixamorig:LeftForeArm", -0.5, 1.25, 0.0),
                node("mixamorig:LeftHand", -0.7, 1.1, 0.0),
                node("mixamorig:RightArm", 0.2, 1.4, 0.0),
                node("mixamorig:RightForeArm", 0.5, 1.25, 0.0),
                node("mixamorig:RightHand", 0.7, 1.1, 0.0),
                node("mixamorig:LeftUpLeg", -0.1, 0.9, 0.0),
                node("mixamorig:LeftLeg", -0.1, 0.5, 0.0),
                node("mixamorig:LeftFoot", -0.1, 0.1, 0.05),
                node("mixamorig:RightUpLeg", 0.1, 0.9, 0.0),
                node("mixamorig:RightLeg", 0.1, 0.5, 0.0),
                node("mixamorig:RightFoot", 0.1, 0.1, 0.05),
            ],
            meshes: Vec::new(),
        };
        let map = map_avatar(&asset);
        assert!(map.mapped_bone_count() >= 13);
        let lengths = map.bind_pose_lengths(&asset).unwrap();
        assert!((lengths.upper_arm - 0.35).abs() < 0.02);
        assert!((lengths.upper_leg - 0.4).abs() < 0.02);
        asset.skeleton[0].world_transform.columns[3][1] = f32::NAN;
    }
}
