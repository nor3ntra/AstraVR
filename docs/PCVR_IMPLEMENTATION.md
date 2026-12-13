# Windows PCVR implementation notes

## Runtime and graphics setup

VDXR is selected through Virtual Desktop Streamer. AstraVR uses the system OpenXR loader and discovers the active runtime at startup; it does not bundle or hard-code VDXR.

The smoke app requires `XR_KHR_vulkan_enable2`, asks OpenXR for the runtime-compatible Vulkan device, creates a Vulkan session, and submits one color swapchain per stereo eye. It compiles an embedded WGSL diagnostic shader to SPIR-V with Naga and draws a triangle to each eye. It currently waits for the Vulkan graphics queue to become idle after each eye. That is deliberately conservative bring-up synchronization, not a production frame loop.

## Tracking features

- Controller pose, squeeze and thumbstick actions are always the baseline input path.
- `XR_EXT_hand_tracking` is enabled only when advertised. Thumb/index distance supplies a pinch grip fallback.
- `XR_EXT_eye_gaze_interaction` is enabled only when advertised. Gaze pose is read for diagnostics; it is not yet used for shading-rate decisions.
- `XR_FB_body_tracking` is enabled only when advertised. `XR_META_body_tracking_full_body` is also enabled when available and requests the 84-joint set. Without it, the app uses available upper-body tracking plus foot-ground probes.
- Runtime tracking quality and joint validity must be respected. Do not assume every headset exposes hand, eye or full-body data.

## Player physics and interaction

Rapier 0.28 supplies the rigid-body scene, fixed-step gravity, a capsule character controller with slope limits/ground snapping, hand-surface contact queries, and generic dynamic props.

The player loop uses head-yaw-relative thumbstick movement. Climbing anchors a gripping hand to the nearest scene surface and turns hand movement into bounded player translation, then passes that displacement through the capsule collision controller. The interaction test prop preserves its hand-relative offset when grabbed and inherits bounded hand velocity when released.

Five-finger articulation is a spring-damper pose model driven by controller squeeze or hand pinch. Kinematic collision proxy spheres are updated at the base, joints and tips so they can contact ordinary dynamic props. Constrained rigid finger bone chains are still future work.

## Avatar / FBX pipeline

The ufbx importer copies data out of the parser scene into engine-owned buffers:

- Right-handed Y-up metre-space skeleton hierarchy with local and world transforms.
- Expanded triangle-list mesh vertices, normals and UVs.
- Skin clusters with inverse-bind transforms and up to four sorted, normalized influences per vertex.
- Blend-shape target names and per-corner position offsets.

The app can load a user-supplied authorized model, combine all imported mesh geometry for a static per-eye Vulkan preview, and infer common humanoid bone names and bind-pose limb lengths using:

```powershell
cargo run --release --features pcvr-runtime --bin pcvr-smoke -- --avatar "C:\Models\avatar.fbx"
```

The next avatar stage is to upload skin weights and inverse-bind data, evaluate the skeletal pose on the GPU, and apply blend-shape weights. The current mesh preview is still unskinned. The user's requested `naoko.fbx` has not been supplied, so there is no asset-specific rig mapping yet.

## FSR and foveation

AstraVR loads AMD's official Vulkan FSR loader and queries provider versions when Vulkan 1.2 is available. This is SDK discovery only: no upscaler context is created and no FSR dispatch is submitted. A real integration still needs the SDK's Vulkan backend/context descriptors, correctly transitioned input/output resources, depth and motion vectors, jitter, and per-frame dispatch. Keep native resolution as the fallback until the SDK path is active.

Eye gaze is only an optional input path today. VDXR's documented extension set does not guarantee runtime-managed foveation. Eye gaze is read when available, but there is no shading-rate image or dynamic rate map yet. Application-side foveation needs a compatible Vulkan fragment-shading-rate feature and a validated gaze-to-rate-map path; otherwise render uniformly.

## Build and hardware test gates

Windows CI performs:
1. Core Rust tests.
2. PCVR library tests with Rapier/ufbx enabled.
3. OpenXR/Vulkan executable compile check.
4. Windows x64 release build and artifact upload.

Hardware acceptance still needs to verify the active VDXR runtime, headset session startup, visible stereo output, controller actions, hand/body/gaze availability, player collision and climbing, FSR mode, foveation mode, reprojection and frame timing on the target system.
