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
Early source foundation, not yet a runnable VR application. Current library includes tracking types, avatar scaling/two-bone IK, collision-query interfaces, foot snap helpers, generic prop grabbing, and render capability configuration. Concrete Rapier world, OpenXR session/swapchain, Vulkan renderer, FBX importer, and native FSR bridge remain to be implemented and tested on the target PC/runtime.

## Build
Run cargo test.

## Assets
The requested naoko.fbx is not present in the repository. The importer should treat outfit meshes and morph targets as data-driven content, not hard-coded assumptions. Only use model files you are authorized to use. Keep large assets out of Git history; use local assets or an appropriate external asset store.
