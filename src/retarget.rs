//! Semantic humanoid-bone mapping and avatar-relative IK measurements.
//!
//! FBX naming is not standardized. This module maps common Mixamo, Blender, and
//! HumanIK-style labels to a small semantic rig, then measures the user's actual bind pose.

use crate::{
    asset::{FbxAsset, FbxMatrix3x4, FbxSkeletonNode},
    avatar::{FullBodyLengths, FullBodyPose},
};
use glam::{Mat4, Quat, Vec3, Vec4};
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
            (HumanoidBone::LeftUpperArm, pose.shoulders[0]),
            (HumanoidBone::RightShoulder, pose.shoulders[1]),
            (HumanoidBone::RightUpperArm, pose.shoulders[1]),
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

/// CPU-skin a mesh into OpenXR local-space coordinates using the current IK targets.
///
/// The imported FBX contains bind-pose global transforms and per-cluster geometry-to-bone
/// matrices. Retargeted joint positions replace the corresponding bind-pose joint positions;
/// child directions supply a simple swing rotation. This gives the preview a live skinned
/// deformation path while a GPU skinning palette is still a later optimization.
pub fn skin_mesh_positions(
    asset: &FbxAsset,
    mesh_index: usize,
    retargeted_joints: &[RetargetedJoint],
) -> Option<Vec<Vec3>> {
    let mesh = asset.meshes.get(mesh_index)?;
    if mesh.vertices.is_empty() {
        return Some(Vec::new());
    }

    let mut targets_by_node = HashMap::<usize, Vec3>::new();
    for target in retargeted_joints {
        if target.world_position.is_finite() && target.node_index < asset.skeleton.len() {
            targets_by_node.insert(target.node_index, target.world_position);
        }
    }

    // Translate unmapped bones with the hips so the entire rig stays in the tracked body space.
    let root_binding = retargeted_joints.iter().find(|target| target.bone == HumanoidBone::Hips);
    let root_bind = root_binding
        .and_then(|target| asset.skeleton.get(target.node_index))
        .and_then(matrix_position)
        .unwrap_or(Vec3::ZERO);
    let root_live = root_binding
        .map(|target| target.world_position)
        .unwrap_or(root_bind);
    let root_offset = root_live - root_bind;

    let mut skeleton_by_name = HashMap::<String, usize>::new();
    for (index, node) in asset.skeleton.iter().enumerate() {
        skeleton_by_name
            .entry(normalize_bone_name(&node.name))
            .or_insert(index);
    }

    let mut bone_matrices = Vec::<Option<Mat4>>::with_capacity(mesh.bones.len());
    for skin_bone in &mesh.bones {
        let node_index = skeleton_by_name
            .get(&normalize_bone_name(&skin_bone.name))
            .copied();
        let Some(node_index) = node_index else {
            bone_matrices.push(None);
            continue;
        };
        let Some(node) = asset.skeleton.get(node_index) else {
            bone_matrices.push(None);
            continue;
        };
        let bind_world = matrix_to_mat4(node.world_transform);
        let bind_position = matrix_position(node).unwrap_or(Vec3::ZERO);
        let current_position = targets_by_node
            .get(&node_index)
            .copied()
            .unwrap_or(bind_position + root_offset);

        // Aim the bone at its first mapped child to follow the IK chain while preserving
        // the bind-pose twist as far as this position-only solver allows.
        let mut swing = Quat::IDENTITY;
        if let Some((child_index, child)) = asset.skeleton.iter().enumerate().find(|(index, child)| {
            child.parent.as_deref() == Some(node.name.as_str())
                && targets_by_node.contains_key(index)
        }) {
            let bind_child = matrix_position(child).unwrap_or(bind_position);
            let current_child = targets_by_node
                .get(&child_index)
                .copied()
                .unwrap_or(bind_child + root_offset);
            let bind_direction = bind_child - bind_position;
            let current_direction = current_child - current_position;
            if bind_direction.length_squared() > 1.0e-6
                && current_direction.length_squared() > 1.0e-6
            {
                swing = Quat::from_rotation_arc(
                    bind_direction.normalize(),
                    current_direction.normalize(),
                );
            }
        }

        let current_world = Mat4::from_translation(current_position)
            * Mat4::from_quat(swing)
            * Mat4::from_translation(-bind_position)
            * bind_world;
        bone_matrices.push(Some(
            current_world * matrix_to_mat4(skin_bone.inverse_bind),
        ));
    }

    let mut output = Vec::with_capacity(mesh.vertices.len());
    for (vertex_index, vertex) in mesh.vertices.iter().enumerate() {
        let position = Vec3::from_array(vertex.position);
        let mut skinned = Vec3::ZERO;
        let mut total_weight = 0.0_f32;

        if let Some(influences) = mesh.skin_weights.get(vertex_index) {
            for influence in influences {
                if influence.weight <= 0.0 || !influence.weight.is_finite() {
                    continue;
                }
                let Some(matrix) = bone_matrices
                    .get(influence.bone_index as usize)
                    .and_then(|matrix| *matrix)
                else {
                    continue;
                };
                let transformed = matrix.transform_point3(position);
                if transformed.is_finite() {
                    skinned += transformed * influence.weight;
                    total_weight += influence.weight;
                }
            }
        }

        if total_weight > 1.0e-5 {
            output.push(skinned / total_weight);
        } else {
            output.push(position + root_offset);
        }
    }

    Some(output)
}

fn matrix_position(node: &FbxSkeletonNode) -> Option<Vec3> {
    let translation = node.world_transform.columns[3];
    let position = Vec3::new(translation[0], translation[1], translation[2]);
    position.is_finite().then_some(position)
}

fn matrix_to_mat4(matrix: FbxMatrix3x4) -> Mat4 {
    Mat4::from_cols(
        Vec4::new(matrix.columns[0][0], matrix.columns[0][1], matrix.columns[0][2], 0.0),
        Vec4::new(matrix.columns[1][0], matrix.columns[1][1], matrix.columns[1][2], 0.0),
        Vec4::new(matrix.columns[2][0], matrix.columns[2][1], matrix.columns[2][2], 0.0),
        Vec4::new(matrix.columns[3][0], matrix.columns[3][1], matrix.columns[3][2], 1.0),
    )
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
    fn skin_mesh_positions_applies_live_joint_translation() {
        use crate::asset::{FbxInfluence, FbxMeshData, FbxSkinBone, FbxVertex};

        let mut bind_world = FbxMatrix3x4::default();
        bind_world.columns[3] = [0.0, 1.0, 0.0];
        let mut inverse_bind = FbxMatrix3x4::default();
        inverse_bind.columns[3] = [0.0, -1.0, 0.0];

        let asset = FbxAsset {
            summary: FbxAssetSummary::default(),
            skeleton: vec![FbxSkeletonNode {
                name: "Hips".to_owned(),
                is_bone: true,
                world_transform: bind_world,
                ..Default::default()
            }],
            meshes: vec![FbxMeshData {
                name: "body".to_owned(),
                vertices: vec![FbxVertex {
                    position: [0.2, 0.0, 0.0],
                    normal: [0.0, 1.0, 0.0],
                    uv: [0.0, 0.0],
                    source_vertex: 0,
                }],
                indices: vec![0],
                bones: vec![FbxSkinBone {
                    name: "mixamorig:Hips".to_owned(),
                    inverse_bind,
                }],
                skin_weights: vec![[
                    FbxInfluence { bone_index: 0, weight: 1.0 },
                    FbxInfluence::default(),
                    FbxInfluence::default(),
                    FbxInfluence::default(),
                ]],
                morph_targets: Vec::new(),
            }],
        };

        let posed = skin_mesh_positions(
            &asset,
            0,
            &[RetargetedJoint {
                bone: HumanoidBone::Hips,
                node_index: 0,
                world_position: Vec3::new(0.0, 2.0, 0.0),
            }],
        ).unwrap();

        assert!((posed[0] - Vec3::new(0.2, 1.0, 0.0)).length() < 1.0e-4);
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
