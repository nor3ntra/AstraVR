# Windows PCVR implementation notes

## VDXR contract

VDXR is the OpenXR runtime selected by Virtual Desktop Streamer. AstraVR must use the system OpenXR loader and the currently active runtime; it must not bundle, launch, or assume a particular runtime. The VDXR developer extension list documents Vulkan enable/enable2 and requires timeline semaphores when using XR_KHR_vulkan_enable. It also lists hand joints, body joints and eye-gaze extensions, but tracking availability depends on the connected headset.

The currently documented VDXR extension list does not list XR_FB_foveation. Therefore, do not assume runtime-managed foveation. Implement foveation as an optional application-side path: use eye gaze only if XR_EXT_eye_gaze_interaction is advertised and valid at runtime, and use Vulkan fragment shading rate only if the physical device exposes the needed feature/extension. Otherwise render both eyes uniformly. Keep this path behind capability checks.

## FSR 4 / Vulkan

Use the official AMD FSR SDK's Vulkan loader/effect DLL integration. AMD's current SDK documentation describes FSR Upscaling 4.1.2 and Vulkan 1.2 support, with the RX 9070 XT in the supported RX 9000 family. This is not a shader toggle: the renderer must provide the SDK's required color, depth, motion-vector, jitter and frame timing inputs, and must use the SDK's documented API and signed DLLs. Keep a selectable FSR 3.1 fallback and expose the actual active mode in diagnostics. Do not rely on driver override to turn an arbitrary Vulkan renderer into FSR 4.

FSR 4 is temporal upscaling, not a replacement for correct VR stereo rendering or headset reprojection. Validate image stability and latency at the headset's target refresh rate before enabling it by default.

## OpenXR/Vulkan smoke application

The first bring-up milestone is implemented in src/bin/pcvr-smoke.rs. It creates an OpenXR HMD session, negotiates the runtime-selected Vulkan physical device using XR_KHR_vulkan_enable2, creates a separate swapchain for each eye, and submits a stereo projection layer. The diagnostic plate is composed from Vulkan render-pass clear rectangles with deliberately different left/right colors. The frame loop currently serializes GPU work with queue_wait_idle; it is a correctness-oriented bring-up path, not a performance renderer. Build/run with cargo run --features pcvr-runtime --bin pcvr-smoke on Windows.

## Renderer milestones

1. OpenXR instance/system/session and Vulkan binding; enumerate extensions and physical-device requirements; create per-view swapchains.
2. Test-plate scene with forward baseline and GPU timing; then deferred G-buffer and stereo rendering.
3. Add optional FSR SDK integration with explicit FSR 4 / FSR 3 / off reporting.
4. Add capability-gated eye-gaze foveation via Vulkan shading-rate support; uniform rendering fallback.
5. Add Rapier-backed capsule controller, contact/slide resolution, climbing contacts and foot probes.
6. Add FBX import, skeleton mapping, morph-target/outfit enumeration and avatar retargeting.

## Test requirements

- Windows CI runs cargo test and cargo check with the pcvr-runtime feature.
- Hardware validation must be performed on the target RX 9070 XT with VDXR active; a CI build cannot certify runtime extension or frame pacing behavior.
- Capture CPU/GPU frame timings, dropped frames, reprojection rate, render resolution, upscaler mode and gaze validity in a diagnostic overlay.
