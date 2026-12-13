//! FBX scene ingestion for user-provided, authorized avatar/outfit assets.
//! This first pass inventories the model's hierarchy and deformation data so the runtime
//! can map the actual rig instead of relying on a hard-coded avatar skeleton.

use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FbxAssetSummary {
    pub nodes: Vec<FbxNodeSummary>,
    pub meshes: Vec<FbxMeshSummary>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FbxNodeSummary {
    pub name: String,
    pub parent: Option<String>,
    pub has_mesh: bool,
    pub is_bone: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FbxMeshSummary {
    pub name: String,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub skin_deformer_count: usize,
    /// Blend-shape channel names; these become the model's runtime morph-target registry.
    pub blend_shapes: Vec<String>,
}

/// Load an FBX scene and normalize transforms to right-handed Y-up metres.
/// ufbx supports classic FBX skin deformers and blend deformers; this routine reports
/// their names/counts for rig binding and outfit selection in the next asset-pipeline stage.
pub fn inspect_fbx(path: impl AsRef<Path>) -> Result<FbxAssetSummary, String> {
    let path = path.as_ref();
    let path_text = path
        .to_str()
        .ok_or_else(|| "FBX path is not valid UTF-8".to_owned())?;

    let options = ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        ..Default::default()
    };
    let scene = ufbx::load_file(path_text, options)
        .map_err(|error| format!("Failed to parse FBX {}: {error:?}", path.display()))?;

    let mut summary = FbxAssetSummary::default();

    for node in &scene.nodes {
        summary.nodes.push(FbxNodeSummary {
            name: node.element.name.to_string(),
            parent: node.parent.as_ref().map(|parent| parent.element.name.to_string()),
            has_mesh: node.mesh.is_some(),
            is_bone: node.bone.is_some(),
        });
    }

    for mesh in &scene.meshes {
        let mut blend_shapes = Vec::new();
        for deformer in &mesh.blend_deformers {
            for channel in &deformer.channels {
                let name = channel.element.name.to_string();
                if !blend_shapes.iter().any(|existing| existing == &name) {
                    blend_shapes.push(name);
                }
            }
        }

        let mut skin_deformer_count = 0;
        for _ in &mesh.skin_deformers {
            skin_deformer_count += 1;
        }

        summary.meshes.push(FbxMeshSummary {
            name: mesh.element.name.to_string(),
            vertex_count: mesh.num_vertices,
            triangle_count: mesh.num_triangles,
            skin_deformer_count,
            blend_shapes,
        });
    }

    if summary.nodes.is_empty() {
        summary.warnings.push("FBX scene has no hierarchy nodes.".to_owned());
    }
    if summary.meshes.is_empty() {
        summary.warnings.push("FBX scene has no polygon meshes.".to_owned());
    }

    Ok(summary)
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
        let result = inspect_fbx("this-file-does-not-exist-astravr.fbx");
        assert!(result.is_err());
    }
}
