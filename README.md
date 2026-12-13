# AstraVR

Windows x64 PCVR experiment targeting the system OpenXR loader, Virtual Desktop's VDXR runtime, and Vulkan.

## Target system

- Windows 10/11 x64
- AMD Radeon RX 9070 XT (RDNA 4)
- AMD Ryzen 7 7800X3D and 32 GB RAM
- VDXR selected as the active OpenXR runtime in Virtual Desktop Streamer
- A headset connected before launching

## Implemented and build-checked

The Windows CI pipeline checks and tests:

- OpenXR instance/session creation, Vulkan enable2 negotiation, stereo swapchains and per-eye projection submission.
- A Vulkan shader pipeline that compiles embedded WGSL into SPIR-V with Naga and draws a diagnostic triangle to each eye.
- OpenXR controller pose, squeeze and thumbstick actions with Touch and Index interaction-profile suggestions.
- Optional hand-joint tracking and pinch-derived grip input when XR_EXT_hand_tracking is advertised.
- Optional eye-gaze pose tracking when XR_EXT_eye_gaze_interaction is advertised, with uniform-rendering fallback.
- Optional XR_FB_body_tracking with XR_META_body_tracking_full_body when both are advertised; otherwise controller/hand targets and foot probes are used.
- Rapier 0.28 collision world, capsule character movement, thumbstick locomotion, hand contact queries, and collision-constrained climbing movement.
- A generic physics prop with preserved hand-relative grab offset and bounded release velocity.
- A spring-driven procedural five-finger articulation model.
- Full-body two-bone IK for both arms and legs using avatar segment measurements.
- FBX import through ufbx into engine-owned CPU buffers: triangle geometry, positions, normals, UVs, skeleton hierarchy/transforms, skin-cluster inverse binds, four normalized vertex influences, and blend-shape position offsets.

The CI workflow runs core tests, PCVR library tests, an executable compile check, a Windows x64 release build, and publishes the release executable as the `astravr-pcvr-win64` artifact.

## Build and run

Install Rust on Windows, connect the headset, start Virtual Desktop Streamer, and select VDXR as the active OpenXR runtime. From the repository root:

```powershell
cargo test
cargo test --features pcvr-runtime --lib
cargo run --release --features pcvr-runtime --bin pcvr-smoke
```

To load an authorized FBX avatar into CPU-side runtime buffers during startup:

```powershell
cargo run --release --features pcvr-runtime --bin pcvr-smoke -- --avatar "C:\Models\avatar.fbx"
```

The executable discovers whichever OpenXR runtime is active; it does not change runtime selection. It needs a working OpenXR loader and Vulkan driver on the PC.

## Remaining work before this is a complete player controller

This is still an integration/build milestone, not the finished player controller. Important missing pieces are:

- A full scene renderer with camera projection, depth, mesh vertex buffers, material/shader management and a deferred G-buffer. The Vulkan renderer is currently a stereo diagnostic triangle/test plate.
- GPU upload and rendering of imported FBX geometry, skinning and morph targets. FBX data is now parsed into CPU-side buffers, but it is not yet rendered as the avatar.
- Mapping the imported skeleton's actual bone names and bind-pose lengths to the full-body IK rig, and applying the IK pose to a skinned mesh.
- Collision-aware finger rigid bodies. Finger articulation is spring-driven pose data, not per-joint collision simulation.
- Full generic prop rendering/interaction beyond the single test prop.
- Application-side foveated rendering. Gaze input is optional, but the renderer does not yet apply Vulkan variable-rate shading.
- AMD FSR 4 SDK integration. This executable does not load or invoke the AMD FSR SDK and does not claim FSR 4 or frame generation is active.
- GPU fences/timeline-semaphore frame pacing and performance work. The bring-up renderer waits for the graphics queue after each eye and is not tuned for VR frame times.

VDXR extensions vary with headset and runtime version. Hand, body and eye tracking are capability-gated. A green CI build does not prove headset startup, tracking availability, display output or target frame time. Those require a real Windows PC, headset and VDXR runtime test.

## Asset licensing

The requested `naoko.fbx` is not present in this repository. Supply only model files and outfit data you are authorized to use. The importer is data-driven and does not extract proprietary game assets.
