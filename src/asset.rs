//! FBX scene ingestion for user-provided, authorized avatar and outfit assets.
//!
//! ufbx parses and normalizes the source scene. This module copies the required data
//! into engine-owned Rust buffers so the scene can outlive the parser's FBX allocation.

use std::path::Path;

const MAX_MESH_VERTEX_CORNERS: usize = 8_000_000;
const MAX_BONES_PER_VERTEX: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FbxMatrix3x4 {
    /// Three basis columns and one translation column, copied from ufbx's matrix layout.
    pub columns: [[f32; 3]; 4],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FbxAsset {
    pub summary: FbxAssetSummary,
    pub skeleton: Vec<FbxSkeletonNode>,
    pub meshes: Vec<FbxMeshData>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FbxAssetSummary {
    pub nodes: Vec<FbxNodeSummary>,
    pub meshes: Vec<FbxMeshSummary>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FbxNodeSummary {
    pub name: String,
    pub parent: Option<String>,
    pub has_mesh: bool,
    pub is_bone: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FbxSkeletonNode {
    pub name: String,
    pub parent: Option<String>,
    pub local_translation: [f32; 3],
    pub local_rotation_xyzw: [f32; 4],
    pub local_scale: [f32; 3],
    pub world_transform: FbxMatrix3x4,
    pub is_bone: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FbxMeshSummary {
    pub name: String,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub skin_deformer_count: usize,
    pub blend_shapes: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FbxVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    /// FBX control-point index, useful for matching skin and morph data.
    pub source_vertex: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FbxInfluence {
    pub bone_index: u16,
    pub weight: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FbxSkinBone {
    pub name: String,
    pub inverse_bind: FbxMatrix3x4,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FbxMorphTarget {
    pub name: String,
    /// Position deltas aligned to FbxMeshData.vertices.
    pub position_offsets: Vec<[f32; 3]>,
    /// Normal deltas aligned to FbxMeshData.vertices.
    pub normal_offsets: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FbxMeshData {
    pub name: String,
    /// Expanded triangle-list vertices; corners are expanded to preserve UV/normal seams.
    pub vertices: Vec<FbxVertex>,
    /// Sequential indices into vertices (the mesh is stored as a triangle list).
    pub indices: Vec<u32>,
    pub bones: Vec<FbxSkinBone>,
    /// Up to four normalized influences per expanded vertex.
    pub skin_weights: Vec<[FbxInfluence; MAX_BONES_PER_VERTEX]>,
    pub morph_targets: Vec<FbxMorphTarget>,
}

/// Load an FBX file and copy mesh geometry, skin clusters, blend-shape offsets and hierarchy.
///
/// Geometry is converted to right-handed Y-up metres. Only use files you have permission
/// to load and use. The parser owns no data returned by this function.
pub fn load_fbx(path: impl AsRef<Path>) -> Result<FbxAsset, String> {
    let path = path.as_ref();
    let path_text = path
        .to_str()
        .ok_or_else(|| "FBX path is not valid UTF-8".to_owned())?;

    let options = ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        generate_missing_normals: true,
        ..Default::default()
    };
    let scene = ufbx::load_file(path_text, options)
        .map_err(|error| format!("Failed to parse FBX {}: {error:?}", path.display()))?;

    let mut asset = FbxAsset::default();

    for node in &scene.nodes {
        let name = node.element.name.to_string();
        let parent = node.parent.as_ref().map(|parent| parent.element.name.to_string());
        asset.summary.nodes.push(FbxNodeSummary {
            name: name.clone(),
            parent: parent.clone(),
            has_mesh: node.mesh.is_some(),
            is_bone: node.bone.is_some(),
        });
        let translation = node.local_transform.translation;
        let rotation = node.local_transform.rotation;
        let scale = node.local_transform.scale;
        asset.skeleton.push(FbxSkeletonNode {
            name,
            parent,
            local_translation: [translation.x as f32, translation.y as f32, translation.z as f32],
            local_rotation_xyzw: [
                rotation.x as f32,
                rotation.y as f32,
                rotation.z as f32,
                rotation.w as f32,
            ],
            local_scale: [scale.x as f32, scale.y as f32, scale.z as f32],
            world_transform: matrix_to_columns(node.node_to_world),
            is_bone: node.bone.is_some(),
        });
    }

    for mesh in &scene.meshes {
        let corner_count = mesh.num_indices;
        if corner_count > MAX_MESH_VERTEX_CORNERS {
            return Err(format!(
                "FBX mesh '{}' has {corner_count} polygon corners; safety limit is {MAX_MESH_VERTEX_CORNERS}.",
                mesh.element.name
            ));
        }

        let mut summary = FbxMeshSummary {
            name: mesh.element.name.to_string(),
            vertex_count: mesh.num_vertices,
            triangle_count: mesh.num_triangles,
            skin_deformer_count: mesh.skin_deformers.len(),
            blend_shapes: Vec::new(),
        };

        let mut source_influences = vec![Vec::<FbxInfluence>::new(); mesh.num_vertices];
        let mut bones = Vec::<FbxSkinBone>::new();

        for deformer in &mesh.skin_deformers {
            let first_bone = bones.len();
            for cluster in &deformer.clusters {
                let name = cluster
                    .bone_node
                    .as_ref()
                    .map(|node| node.element.name.to_string())
                    .unwrap_or_else(|| cluster.element.name.to_string());
                bones.push(FbxSkinBone {
                    name,
                    inverse_bind: matrix_to_columns(cluster.geometry_to_bone),
                });
            }

            for (source_vertex, range) in deformer.vertices.iter().enumerate() {
                if source_vertex >= source_influences.len() {
                    break;
                }
                let start = range.weight_begin as usize;
                let end = start.saturating_add(range.num_weights as usize).min(deformer.weights.len());
                for weight_index in start..end {
                    let weight = deformer.weights[weight_index];
                    let cluster_index = weight.cluster_index as usize;
                    let Some(bone_index) = first_bone.checked_add(cluster_index) else {
                        continue;
                    };
                    if bone_index >= bones.len() || !weight.weight.is_finite() || weight.weight <= 0.0 {
                        continue;
                    }
                    source_influences[source_vertex].push(FbxInfluence {
                        bone_index: bone_index.min(u16::MAX as usize) as u16,
                        weight: weight.weight as f32,
                    });
                }
            }
        }

        let mut morph_sources = Vec::<(String, ufbx::Ref<ufbx::BlendShape>)>::new();
        for deformer in &mesh.blend_deformers {
            for channel in &deformer.channels {
                if let Some(shape) = channel.target_shape.as_ref() {
                    let name = if !channel.element.name.is_empty() {
                        channel.element.name.to_string()
                    } else {
                        shape.element.name.to_string()
                    };
                    if !summary.blend_shapes.iter().any(|existing| existing == &name) {
                        summary.blend_shapes.push(name.clone());
                        morph_sources.push((name, shape.clone()));
                    }
                }
            }
        }

        let mut mesh_data = FbxMeshData {
            name: mesh.element.name.to_string(),
            bones,
            ..Default::default()
        };

        let mut triangulated = vec![0_u32; mesh.max_face_triangles.saturating_mul(3).max(3)];
        let estimated_indices = mesh.num_triangles.saturating_mul(3);
        mesh_data.vertices.reserve(estimated_indices);
        mesh_data.indices.reserve(estimated_indices);
        mesh_data.skin_weights.reserve(estimated_indices);
        for (name, _) in &morph_sources {
            mesh_data.morph_targets.push(FbxMorphTarget {
                name: name.clone(),
                ..Default::default()
            });
        }

        for face in &mesh.faces {
            if face.num_indices < 3 {
                continue;
            }
            let triangle_count = mesh.triangulate_face(&mut triangulated, *face) as usize;
            let index_count = triangle_count.saturating_mul(3);
            for corner in triangulated.iter().take(index_count) {
                let corner_index = *corner as usize;
                if corner_index >= mesh.num_indices {
                    return Err(format!(
                        "FBX mesh '{}' produced an invalid polygon-corner index.",
                        mesh.element.name
                    ));
                }

                let position = mesh.vertex_position[corner_index];
                let normal = if mesh.vertex_normal.exists {
                    mesh.vertex_normal[corner_index]
                } else {
                    ufbx::Vec3::zero()
                };
                let uv = if mesh.vertex_uv.exists {
                    mesh.vertex_uv[corner_index]
                } else {
                    ufbx::Vec2::zero()
                };
                let source_vertex = mesh.vertex_indices[corner_index] as usize;

                let vertex = FbxVertex {
                    position: [position.x as f32, position.y as f32, position.z as f32],
                    normal: [normal.x as f32, normal.y as f32, normal.z as f32],
                    uv: [uv.x as f32, uv.y as f32],
                    source_vertex: source_vertex.min(u32::MAX as usize) as u32,
                };
                let expanded_index = mesh_data.vertices.len();
                if expanded_index > u32::MAX as usize {
                    return Err(format!("FBX mesh '{}' exceeds 32-bit index capacity.", mesh.element.name));
                }
                mesh_data.vertices.push(vertex);
                mesh_data.indices.push(expanded_index as u32);
                mesh_data.skin_weights.push(pack_influences(
                    source_influences.get(source_vertex).map(Vec::as_slice).unwrap_or(&[]),
                ));

                for (morph_index, (_, shape)) in morph_sources.iter().enumerate() {
                    let offset = shape.get_vertex_offset(source_vertex);
                    let target = &mut mesh_data.morph_targets[morph_index];
                    target.position_offsets.push([
                        offset.x as f32,
                        offset.y as f32,
                        offset.z as f32,
                    ]);
                    target.normal_offsets.push([0.0, 0.0, 0.0]);
                }
            }
        }

        if mesh_data.vertices.is_empty() {
            asset.summary.warnings.push(format!(
                "Mesh '{}' contains no renderable triangles.",
                mesh.element.name
            ));
        }
        if mesh_data.bones.len() > u16::MAX as usize {
            asset.summary.warnings.push(format!(
                "Mesh '{}' has more than 65535 skin clusters; indices above that range are clamped.",
                mesh.element.name
            ));
        }
        asset.summary.meshes.push(summary);
        asset.meshes.push(mesh_data);
    }

    if asset.summary.nodes.is_empty() {
        asset.summary.warnings.push("FBX scene has no hierarchy nodes.".to_owned());
    }
    if asset.summary.meshes.is_empty() {
        asset.summary.warnings.push("FBX scene has no polygon meshes.".to_owned());
    }

    Ok(asset)
}

/// Load an FBX file and return its hierarchy/deformation inventory.
pub fn inspect_fbx(path: impl AsRef<Path>) -> Result<FbxAssetSummary, String> {
    Ok(load_fbx(path)?.summary)
}

fn matrix_to_columns(matrix: ufbx::Matrix) -> FbxMatrix3x4 {
    FbxMatrix3x4 {
        columns: [
            [matrix.m00 as f32, matrix.m10 as f32, matrix.m20 as f32],
            [matrix.m01 as f32, matrix.m11 as f32, matrix.m21 as f32],
            [matrix.m02 as f32, matrix.m12 as f32, matrix.m22 as f32],
            [matrix.m03 as f32, matrix.m13 as f32, matrix.m23 as f32],
        ],
    }
}

fn pack_influences(influences: &[FbxInfluence]) -> [FbxInfluence; MAX_BONES_PER_VERTEX] {
    let mut sorted = influences
        .iter()
        .copied()
        .filter(|influence| influence.weight.is_finite() && influence.weight > 0.0)
        .collect::<Vec<_>>();
    sorted.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    sorted.truncate(MAX_BONES_PER_VERTEX);

    let total = sorted.iter().map(|influence| influence.weight).sum::<f32>();
    let mut packed = [FbxInfluence::default(); MAX_BONES_PER_VERTEX];
    if total > 1.0e-6 {
        for (destination, influence) in packed.iter_mut().zip(sorted) {
            *destination = FbxInfluence {
                bone_index: influence.bone_index,
                weight: influence.weight / total,
            };
        }
    }
    packed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_summary_is_safe_to_construct() {
        let summary = FbxAssetSummary::default();
        assert!(summary.nodes.is_empty());
        assert!(summary.meshes.is_empty());
        assert!(summary.warnings.is_empty());
    }

    #[test]
    fn invalid_paths_return_an_error() {
        let result = load_fbx("this-file-does-not-exist-astravr.fbx");
        assert!(result.is_err());
    }

    #[test]
    fn skin_influences_are_sorted_and_normalized_to_four() {
        let influences = [
            FbxInfluence { bone_index: 0, weight: 0.1 },
            FbxInfluence { bone_index: 1, weight: 0.4 },
            FbxInfluence { bone_index: 2, weight: 0.3 },
            FbxInfluence { bone_index: 3, weight: 0.15 },
            FbxInfluence { bone_index: 4, weight: 0.05 },
        ];
        let packed = pack_influences(&influences);
        assert_eq!(packed[0].bone_index, 1);
        assert_eq!(packed[1].bone_index, 2);
        assert!((packed.iter().map(|item| item.weight).sum::<f32>() - 1.0).abs() < 1.0e-5);
    }
}
