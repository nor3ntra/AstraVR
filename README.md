# AstraVR

Windows x64 PCVR experiment targeting the system OpenXR loader, Virtual Desktop's VDXR runtime, and Vulkan.

## Target system

- Windows 10/11 x64
- AMD Radeon RX 9070 XT (RDNA 4)
- AMD Ryzen 7 7800X3D and 32 GB RAM
- VDXR selected as the active OpenXR runtime in Virtual Desktop Streamer
- A headset connected before launching

## Implemented and build-checked

The current Windows CI pipeline verifies:

- OpenXR instance/session creation and Vulkan enable2 device negotiation with the active runtime.
- Two independent stereo swapchains and a Vulkan graphics pipeline that compiles embedded WGSL to SPIR-V using Naga and draws a diagnostic triangle into both eyes.
- OpenXR controller actions for left/right grip poses, squeeze values and thumbsticks, with Touch and Index profile suggestions.
- Optional OpenXR hand tracking and pinch-derived grip values when XR_EXT_hand_tracking is exposed by the runtime.
- Optional eye-gaze pose input when XR_EXT_eye_gaze_interaction is exposed by the runtime. When unavailable, the app falls back to uniform, gaze-independent rendering.
- Rapier 0.28 scene collision, a kinematic player capsule, thumbstick locomotion, nearby hand-surface contact queries and anchored climbing translation.
- A generic physics test prop with squeeze-to-grab, preserved hand-relative offset and bounded release velocity.
- A spring-driven procedural five-finger articulation model.
- A full-body two-bone IK solver for both arms and both legs, with avatar-specific segment lengths.
- FBX hierarchy/mesh/skin-deformer/blend-shape metadata inspection through ufbx for an asset supplied by the user and authorized for use.

The latest Windows CI run passed the core tests, all 12 PCVR library tests, and the OpenXR/Vulkan executable check. The workflow now also builds a release executable and publishes it as the `astravr-pcvr-win64` artifact.

## Build and run

Install Rust on Windows, connect the headset, start Virtual Desktop Streamer, and select VDXR as the active OpenXR runtime. From the repository root:

```powershell
cargo test
cargo test --features pcvr-runtime --lib
cargo run --release --features pcvr-runtime --bin pcvr-smoke
```

To inspect an authorized FBX model on startup:

```powershell
cargo run --release --features pcvr-runtime --bin pcvr-smoke -- --avatar "C:\Models\avatar.fbx"
```

The executable discovers the active OpenXR runtime; it does not change runtime selection. It needs a working OpenXR loader and Vulkan driver installed on the Windows PC.

## Remaining work before this is a complete player controller

This is still a development bring-up build, not the finished project. Important missing pieces are:

- A real 3D scene renderer with depth, camera projection matrices, geometry buffers, material/shader management, and a deferred G-buffer. The current renderer is a stereo diagnostic triangle/test plate, not a full 3D world.
- A mesh/skeleton importer that uploads FBX geometry, skin weights, bind poses and morph-target deltas to the GPU. The current FBX code inventories metadata; it does not yet render or retarget the requested avatar.
- Wiring the full-body IK solver and foot-ground probes into a skinned avatar, plus runtime body tracking when the headset/runtime supports it.
- Collision-aware finger rigid bodies. Current finger articulation is spring-driven procedural pose data, not per-joint physics collision.
- A finished generic prop rendering and interaction system beyond the physics test object.
- Real application-side foveated rendering. Eye gaze is optional input only; the current renderer does not apply variable-rate shading or runtime foveation.
- AMD FSR 4 SDK integration. The current binary does not load or invoke AMD's FSR SDK, and it does not claim FSR 4 or frame generation is active.
- GPU synchronization/frame pacing optimization. The bring-up renderer currently waits for the graphics queue after each eye and is not performance tuned.

VDXR extension support varies by headset and runtime version. Hand tracking, body tracking, eye gaze and any foveation path must remain optional capability-checked features. A green CI build does not prove that the app boots on a particular headset or meets headset frame-time targets; that must be tested on the actual Windows PC and VDXR setup.

## Asset licensing

The requested `naoko.fbx` is not present in this repository. Supply only model files and outfit data you are authorized to use. The importer is data-driven and does not include or extract proprietary game assets.
