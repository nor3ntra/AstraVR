# AstraVR

Windows x64 PCVR player-controller experiment for the system OpenXR loader, Virtual Desktop's VDXR runtime, and Vulkan.

## Target PC

- Windows 10/11 x64
- AMD Radeon RX 9070 XT (RDNA 4)
- AMD Ryzen 7 7800X3D and 32 GB RAM
- VDXR selected as the active OpenXR runtime in Virtual Desktop Streamer
- Headset connected before launching

## Current boot path

Build and run from Windows PowerShell with Rust installed:

```powershell
cargo test
cargo test --features pcvr-runtime --lib
cargo run --release --features pcvr-runtime --bin pcvr-smoke
```

Load an authorized FBX avatar by adding:

```powershell
cargo run --release --features pcvr-runtime --bin pcvr-smoke -- --avatar "C:\Models\avatar.fbx"
```

The app discovers the active OpenXR runtime; it does not modify Windows runtime selection. AMD's signed FSR Vulkan loader/effect DLLs are optional and are not bundled.

## Implemented foundations

- OpenXR HMD startup and Vulkan enable2 device negotiation with the active runtime.
- Two per-eye OpenXR swapchains, depth attachments, asymmetric eye projections, a Naga WGSL-to-SPIR-V Vulkan graphics pipeline, and triangle-list vertex-buffer rendering.
- OpenXR controller pose, squeeze and thumbstick actions with Touch and Index interaction-profile suggestions.
- Optional hand-joint tracking with pinch-derived grip and spring-driven procedural finger articulation.
- Optional eye-gaze input through `XR_EXT_eye_gaze_interaction`.
- Optional `XR_FB_body_tracking`, plus the Meta 84-joint full-body set when both required extensions are advertised.
- Rapier 0.28 scene collision, a kinematic player capsule, thumbstick locomotion, hand-surface contact queries, and anchored climbing displacement.
- A generic, non-weapon physics prop with a preserved hand-relative grab offset and bounded release velocity.
- Two-bone IK for both arms and legs, with segment lengths measured from a mapped avatar bind pose where available.
- FBX ingestion through ufbx: expanded triangle-list geometry, normals, UVs, hierarchy transforms, skin cluster data, and blend-shape position offsets.
- Semantic humanoid mapping and a CPU skinning preview that consumes live IK targets when an authorized skinned avatar is supplied.
- Optional AMD FSR SDK provider enumeration through the signed loader when it is installed and Vulkan 1.2 is supported.

## What is not finished

This is a development boot path, not yet the complete feature set originally described.

- **FSR 4 is detected, not dispatched.** The app probes the official SDK provider versions; it does not create an upscaler context or dispatch FSR. A proper temporal renderer with color, depth, motion-vector, jitter, and output resources is still required.
- **Foveated rendering is not active.** Eye gaze is available as input only. VDXR/runtime foveation and application-side Vulkan variable-rate shading still need a supported runtime/GPU path and shading-rate image/pipeline implementation.
- **Deferred rendering is not implemented.** The current Vulkan renderer is a forward diagnostic mesh preview with a depth attachment, not a multi-target G-buffer and lighting pipeline.
- **Finger joints are procedurally spring-driven, not separate collision-enabled rigid bodies.**
- **The FBX mesh is CPU-skinned for preview.** There is not yet a production GPU skinning palette, full material/texture import, normal/tangent morph updates, or outfit-specific runtime controls.
- **The test scene is primitive.** The Rapier collision room exists, but it is not a complete authored level or scene asset pipeline.
- **Performance is not tuned.** The bring-up renderer waits for the graphics queue after each eye and is not suitable for judging final headset frame time.

Tracking extensions are optional and vary by headset/runtime. Missing hand, gaze or body data falls back to controller input and foot probes. A successful Rust build alone does not prove headset startup, stereo display, controller bindings, FSR availability, or frame-time targets; those require testing on the target Windows PC and VDXR headset.

## Asset licensing

The requested `naoko.fbx` file is not present in this repository. The importer accepts user-supplied assets; only load model/outfit files you are authorized to use. It does not extract proprietary game assets.
