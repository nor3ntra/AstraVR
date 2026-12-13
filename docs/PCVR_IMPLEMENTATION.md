# Windows PCVR implementation notes

## Runtime bring-up

VDXR is selected through Virtual Desktop Streamer. AstraVR uses the system OpenXR loader and discovers the active runtime; it does not bundle or hard-code VDXR.

The executable requires `XR_KHR_vulkan_enable2`, negotiates a Vulkan API version with the runtime (preferring 1.2 for the AMD FSR SDK path, with a 1.1 fallback), requests the runtime-selected physical device, creates a Vulkan session, and submits one color swapchain per stereo eye. The renderer has per-eye depth attachments, a WGSL-to-SPIR-V shader path, and a CPU-uploaded triangle-list mesh buffer.

## Tracking and player loop

- Controller grip poses, squeeze values, and thumbsticks are the baseline.
- `XR_EXT_hand_tracking` is optional; thumb/index distance supplies pinch grip.
- `XR_EXT_eye_gaze_interaction` is optional; gaze is read as a tracked pose. It is not yet connected to a shading-rate system.
- `XR_FB_body_tracking` is optional. `XR_META_body_tracking_full_body` enables the extended lower-body set when advertised.
- Rapier 0.28 provides the collision world, kinematic capsule movement, slope handling, ground snap, and hand contact queries. Anchored hand movement feeds the same capsule collision path.
- Generic prop grabbing preserves the hand-local grip offset and applies a bounded release velocity.

## Avatar pipeline

The ufbx importer copies FBX hierarchy transforms, triangle-corner geometry, normals, UVs, skin clusters and blend-shape position offsets into Rust-owned buffers. The semantic mapper recognizes common humanoid bone labels and derives avatar-relative limb lengths. The CPU skinning preview applies live IK joint translations and bone swing rotations to imported skin weights before the Vulkan vertex buffer is updated.

This is a bring-up skinning path. It is not yet the production GPU skinning implementation, complete FBX material pipeline, or full blend-shape animation system. Only user-authorized avatar/outfit assets should be loaded.

## AMD FSR SDK

When Vulkan 1.2 is available and the official signed AMD Vulkan loader DLL is beside the executable, AstraVR calls the documented FSR API version query with the runtime-selected Vulkan device. It logs the returned provider names and detects FSR 4 provider availability. It does not yet create an FSR upscaler context or dispatch the effect.

The documented SDK path needs input color, depth and motion vectors, jitter information, an output resource and appropriate Vulkan synchronization. Do not enable FSR based only on the provider probe.

## Not implemented yet

- Deferred G-buffer and lighting passes.
- Active foveated rendering / Vulkan VRS. Eye gaze is only input data at present.
- FSR upscaler context creation and per-frame dispatch.
- Collision-enabled rigid-body finger joints.
- Production GPU skinning and complete material/texture/morph-target rendering.
- Final performance pacing, motion reprojection validation, and target headset soak testing.

The current renderer waits for the graphics queue after each eye. It is a correctness-oriented bring-up path, not a performance baseline.
