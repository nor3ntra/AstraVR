# AstraVR

Windows x64 PCVR experiment targeting Virtual Desktop's VDXR OpenXR runtime and Vulkan.

## Target
- Windows 10/11 x64
- AMD Radeon RX 9070 XT (RDNA 4)
- AMD Ryzen 7 7800X3D, 32 GB RAM
- OpenXR runtime selected by Virtual Desktop Streamer (VDXR)

## Architecture
- Rust simulation core; Vulkan renderer behind a backend boundary.
- Discover OpenXR runtime at startup; never hard-code or bundle VDXR.
- Deferred G-buffer, stereo views, GPU-driven submission, and foveation only when a supported gaze/foveation path is exposed.
- AMD FSR SDK via its official Vulkan loader/effect DLLs and a narrow native FFI bridge. Query runtime/device capabilities and report FSR 3 fallback explicitly; do not mislabel it FSR 4.
- Avatar proportions derive from imported bind-pose bone lengths. Tracking drives targets; procedural IK solves limbs. Foot probes and collision are separate from visual pose solving.
- Generic grabbable props use hand-relative transforms and physics velocities on release.

## Current status
The repository now contains an experimental Windows PCVR smoke application in addition to the Rust simulation foundation. The smoke app:
- Loads the active OpenXR runtime through the system loader and requires XR_KHR_vulkan_enable2.
- Asks OpenXR for the Vulkan physical device and creates the compatible Vulkan device.
- Creates a stereo session with two independent eye swapchains.
- Renders a per-eye diagnostic test plate using Vulkan render-pass clears and submits two projection views to OpenXR.
- Handles the basic READY, STOPPING, EXITING, and loss-pending session transitions.

This is a bring-up test, not the finished player controller or production renderer. It uses a deliberately simple clear-rectangle test pattern and waits for the graphics queue to idle each frame. It does not yet include a geometric 3D scene, depth submission, motion/controller input, Rapier-backed player physics, avatar/FBX loading, foveated rendering, or the AMD FSR SDK bridge. Runtime behavior still needs to be verified on the target Windows PC with a headset connected and VDXR selected.

## Build and run
On Windows, with Rust installed and the intended OpenXR runtime selected:

```powershell
cargo test
cargo run --features pcvr-runtime --bin pcvr-smoke
```

Start Virtual Desktop Streamer and connect the headset before launching. The app discovers whichever OpenXR runtime Windows currently selects; it does not switch runtime settings for you.

## Assets
The requested naoko.fbx is not present in the repository. The importer should treat outfit meshes and morph targets as data-driven content, not hard-coded assumptions. Only use model files you are authorized to use. Keep large assets out of Git history; use local assets or an appropriate external asset store.
