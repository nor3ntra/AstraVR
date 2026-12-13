#[cfg(not(windows))]
fn main() {
    eprintln!("AstraVR's pcvr-smoke executable is Windows-only.");
}

#[cfg(windows)]
fn main() {
    if let Err(error) = app::run() {
        eprintln!("AstraVR PCVR startup failed: {error}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod app {
    use ash::{
        vk::{self, Handle},
        Device, Entry as VulkanEntry, Instance as VulkanInstance,
    };
    use openxr as xr;
    use xr::sys::Handle as _;
    use astravr::asset::{load_fbx, FbxAsset};
    use astravr::avatar::{solve_full_body, FullBodyLengths, FullBodyTargets};
    use astravr::retarget::{map_avatar, skin_mesh_positions, RetargetedJoint};
    use astravr::hand::{FingerHand, FINGER_COUNT, JOINTS_PER_FINGER};
    use astravr::fsr::FsrRuntime;
    use astravr::interaction::{GrabState, Grabbable, RigidPose};
    use astravr::locomotion::{step_climbing, ClimbAnchors};
    use astravr::physics::PhysicsWorld;
    use glam::{Mat4, Quat, Vec3, Vec4};
    use std::{error::Error, ffi::CStr, ptr, time::{Duration, Instant}};

    const VIEW_TYPE: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;

    struct FrameBuffer {
        framebuffer: vk::Framebuffer,
        view: vk::ImageView,
        depth_image: vk::Image,
        depth_memory: vk::DeviceMemory,
        depth_view: vk::ImageView,
    }

    struct EyeSwapchain {
        handle: xr::Swapchain<xr::Vulkan>,
        extent: vk::Extent2D,
        buffers: Vec<FrameBuffer>,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct GpuVertex {
        position: [f32; 3],
        color: [f32; 3],
    }

    struct GpuMesh {
        buffer: vk::Buffer,
        memory: vk::DeviceMemory,
        vertex_count: u32,
        cpu_vertices: Vec<GpuVertex>,
    }

    pub fn run() -> Result<(), Box<dyn Error>> {
        // Optional authorized avatar asset: import engine-owned geometry, skeleton,
        // skinning and morph buffers before entering the runtime.
        let args = std::env::args().skip(1).collect::<Vec<_>>();
        let avatar_asset = if let Some(index) = args.iter().position(|arg| arg == "--avatar") {
            let asset_path = args.get(index + 1)
                .ok_or_else(|| other_error("--avatar requires a path to an authorized FBX file."))?;
            Some(load_fbx(asset_path).map_err(|message| other_error(&message))?)
        } else {
            None
        };

        let avatar_retarget = avatar_asset.as_ref().map(map_avatar);
        let avatar_bind_lengths = avatar_asset.as_ref().and_then(|asset| {
            avatar_retarget.as_ref().and_then(|map| map.bind_pose_lengths(asset))
        });

        if let Some(asset) = avatar_asset.as_ref() {
            println!(
                "Avatar FBX loaded into runtime buffers: {} nodes, {} skeleton nodes, {} meshes.",
                asset.summary.nodes.len(),
                asset.skeleton.len(),
                asset.meshes.len()
            );
            let bone_count = asset.skeleton.iter().filter(|node| node.is_bone).count();
            println!("  bones={bone_count}");
            if let Some(map) = avatar_retarget.as_ref() {
                println!("  humanoid_bones_mapped={}", map.mapped_bone_count());
                for warning in &map.warnings {
                    eprintln!("  rig mapping: {warning}");
                }
            }
            if let Some(lengths) = avatar_bind_lengths {
                println!(
                    "  bind-pose lengths: upper/lower arm={:.3}/{:.3}m upper/lower leg={:.3}/{:.3}m",
                    lengths.upper_arm, lengths.lower_arm, lengths.upper_leg, lengths.lower_leg
                );
            }
            for mesh in &asset.meshes {
                let morph_count = mesh.morph_targets.len();
                let influenced_vertices = mesh.skin_weights.iter()
                    .filter(|weights| weights.iter().any(|weight| weight.weight > 0.0))
                    .count();
                println!(
                    "  mesh={} render_vertices={} triangles={} skin_bones={} weighted_vertices={} morph_targets={}",
                    mesh.name,
                    mesh.vertices.len(),
                    mesh.indices.len() / 3,
                    mesh.bones.len(),
                    influenced_vertices,
                    morph_count
                );
                for morph in &mesh.morph_targets {
                    println!("    morph={} offsets={}", morph.name, morph.position_offsets.len());
                }
            }
            for warning in &asset.summary.warnings {
                eprintln!("FBX warning: {warning}");
            }
        }

        // OpenXR selects the active runtime. Do not load or hard-code VDXR directly.
        let xr_entry = unsafe { xr::Entry::load(&())? };
        let available = xr_entry.enumerate_extensions()?;
        if !available.khr_vulkan_enable2 {
            return Err(other_error(
                "The active OpenXR runtime does not expose XR_KHR_vulkan_enable2.",
            ));
        }

        let mut enabled = xr::ExtensionSet::default();
        enabled.khr_vulkan_enable2 = true;
        enabled.ext_hand_tracking = available.ext_hand_tracking;
        enabled.ext_eye_gaze_interaction = available.ext_eye_gaze_interaction;
        enabled.fb_body_tracking = available.fb_body_tracking;
        enabled.meta_body_tracking_full_body = available.meta_body_tracking_full_body;
        let xr_instance = xr_entry.create_instance(
            &xr::ApplicationInfo {
                application_name: "AstraVR",
                application_version: 1,
                engine_name: "AstraVR",
                engine_version: 1,
                api_version: xr::Version::new(1, 0, 0),
            },
            &enabled,
            &[],
            &(),
        )?;

        let runtime = xr_instance.properties()?;
        println!(
            "OpenXR runtime: {} (version {})",
            runtime.runtime_name, runtime.runtime_version
        );
        let system = xr_instance.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)?;
        let blend_modes = xr_instance.enumerate_environment_blend_modes(system, VIEW_TYPE)?;
        let blend_mode = *blend_modes
            .first()
            .ok_or_else(|| other_error("The runtime exposes no stereo blend mode."))?;

        // Use the Vulkan device selected by OpenXR for this headset/runtime.
        let vk_entry = unsafe { VulkanEntry::load()? };
        let requirements = xr_instance.graphics_requirements::<xr::Vulkan>(system)?;
        let vulkan_1_1 = xr::Version::new(1, 1, 0);
        let vulkan_1_2 = xr::Version::new(1, 2, 0);

        let selected_vk_version = if requirements.max_api_version_supported >= vulkan_1_2 {
            vulkan_1_2
        } else if requirements.max_api_version_supported >= vulkan_1_1 {
            eprintln!(
                "Runtime Vulkan maximum is {}; using 1.1. FSR SDK Vulkan integration will remain disabled.",
                requirements.max_api_version_supported
            );
            vulkan_1_1
        } else {
            return Err(other_error(&format!(
                "OpenXR runtime Vulkan maximum {} is below AstraVR's minimum supported 1.1.",
                requirements.max_api_version_supported
            )));
        };

        if selected_vk_version < requirements.min_api_version_supported {
            return Err(other_error(&format!(
                "OpenXR requires Vulkan between {} and {}, but AstraVR's compatible choices are 1.1 or 1.2.",
                requirements.min_api_version_supported,
                requirements.max_api_version_supported
            )));
        }

        let requested_vk_version = vk::make_api_version(
            0,
            selected_vk_version.major() as u32,
            selected_vk_version.minor() as u32,
            selected_vk_version.patch() as u32,
        );
        let app_info = vk::ApplicationInfo::default()
            .application_version(1)
            .engine_version(1)
            .api_version(requested_vk_version);

        let raw_vk_instance = unsafe {
            xr_instance
                .create_vulkan_instance(
                    system,
                    std::mem::transmute(vk_entry.static_fn().get_instance_proc_addr),
                    &vk::InstanceCreateInfo::default().application_info(&app_info) as *const _
                        as *const _,
                )?
                .map_err(|result| other_error(&format!("Vulkan instance creation failed: {result:?}")))?
        };
        let vk_instance = unsafe {
            VulkanInstance::load(
                vk_entry.static_fn(),
                vk::Instance::from_raw(raw_vk_instance as _),
            )
        };

        let physical_device = vk::PhysicalDevice::from_raw(unsafe {
            xr_instance.vulkan_graphics_device(
                system,
                vk_instance.handle().as_raw() as _,
            )? as _
        });
        let properties = unsafe { vk_instance.get_physical_device_properties(physical_device) };
        let gpu_name = unsafe { CStr::from_ptr(properties.device_name.as_ptr()) }
            .to_string_lossy();
        println!("OpenXR-selected Vulkan GPU: {gpu_name}");
        println!("Negotiated Vulkan API: {}.{}.{}", selected_vk_version.major(), selected_vk_version.minor(), selected_vk_version.patch());

        let queue_family_index = unsafe {
            vk_instance
                .get_physical_device_queue_family_properties(physical_device)
        }
        .iter()
        .position(|family| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        .ok_or_else(|| other_error("The OpenXR-selected GPU has no graphics queue."))?
            as u32;

        let queue_priority = [1.0_f32];
        let queue_info = vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family_index)
            .queue_priorities(&queue_priority);
        let queue_infos = [queue_info];
        let device_info = vk::DeviceCreateInfo::default().queue_create_infos(&queue_infos);

        let raw_vk_device = unsafe {
            xr_instance
                .create_vulkan_device(
                    system,
                    std::mem::transmute(vk_entry.static_fn().get_instance_proc_addr),
                    physical_device.as_raw() as _,
                    &device_info as *const _ as *const _,
                )?
                .map_err(|result| other_error(&format!("Vulkan device creation failed: {result:?}")))?
        };
        let vk_device = unsafe {
            Device::load(
                vk_instance.fp_v1_0(),
                vk::Device::from_raw(raw_vk_device as _),
            )
        };
        let queue = unsafe { vk_device.get_device_queue(queue_family_index, 0) };

        let fsr_runtime = if selected_vk_version >= xr::Version::new(1, 2, 0) {
            match FsrRuntime::probe(
                vk_device.handle(),
                physical_device,
                vk_entry.static_fn().get_device_proc_addr,
            ) {
                Ok(runtime) => {
                    println!(
                        "AMD FSR SDK providers: {:?}; FSR4 provider available={}.",
                        runtime.available_versions,
                        runtime.fsr4_provider_available
                    );
                    if runtime.fsr4_provider_available {
                        println!("FSR4 provider detected; upscaler context/dispatch is not active until the temporal render pipeline is integrated.");
                    }
                    Some(runtime)
                }
                Err(error) => {
                    eprintln!("FSR SDK unavailable; native-resolution Vulkan rendering remains enabled: {error}");
                    None
                }
            }
        } else {
            eprintln!("Vulkan 1.2 unavailable; AMD FSR SDK upscaling is disabled.");
            None
        };

        let memory_properties = unsafe {
            vk_instance.get_physical_device_memory_properties(physical_device)
        };
        let gpu_mesh = unsafe {
            create_preview_gpu_mesh(&vk_device, &memory_properties, avatar_asset.as_ref())?
        };
        println!(
            "Vulkan mesh uploaded: {} vertices ({} triangle(s)).",
            gpu_mesh.vertex_count,
            gpu_mesh.vertex_count / 3
        );

        let (session, mut frame_waiter, mut frame_stream) = unsafe {
            xr_instance.create_session::<xr::Vulkan>(
                system,
                &xr::vulkan::SessionCreateInfo {
                    instance: vk_instance.handle().as_raw() as _,
                    physical_device: physical_device.as_raw() as _,
                    device: vk_device.handle().as_raw() as _,
                    queue_family_index,
                    queue_index: 0,
                },
            )?
        };

        let hand_trackers = if available.ext_hand_tracking {
            println!("XR_EXT_hand_tracking available; creating left/right hand trackers.");
            Some((
                session.create_hand_tracker(xr::Hand::LEFT)?,
                session.create_hand_tracker(xr::Hand::RIGHT)?,
            ))
        } else {
            println!("XR_EXT_hand_tracking unavailable; using controller grip inputs.");
            None
        };

        let body_tracking = BodyTrackingRuntime::create(
            &xr_entry,
            &xr_instance,
            &session,
            available.fb_body_tracking,
            enabled.meta_body_tracking_full_body,
        );

        // Standardized OpenXR actions keep controller input independent of a specific headset.
        let action_set = xr_instance.create_action_set("gameplay", "Gameplay", 0)?;
        let left_hand_pose = action_set.create_action::<xr::Posef>(
            "left_hand_pose", "Left Hand Pose", &[],
        )?;
        let right_hand_pose = action_set.create_action::<xr::Posef>(
            "right_hand_pose", "Right Hand Pose", &[],
        )?;
        let left_grip = action_set.create_action::<f32>(
            "left_grip", "Left Grip", &[],
        )?;
        let right_grip = action_set.create_action::<f32>(
            "right_grip", "Right Grip", &[],
        )?;
        let left_stick = action_set.create_action::<xr::Vector2f>(
            "left_stick", "Left Stick", &[],
        )?;
        let right_stick = action_set.create_action::<xr::Vector2f>(
            "right_stick", "Right Stick", &[],
        )?;

        // Gaze is optional: only create an action when the runtime advertises the extension.
        let eye_gaze_pose = if available.ext_eye_gaze_interaction {
            let action = action_set.create_action::<xr::Posef>(
                "eye_gaze_pose", "Eye Gaze Pose", &[],
            )?;
            let profile = xr_instance.string_to_path(
                "/interaction_profiles/ext/eye_gaze_interaction",
            )?;
            let gaze_path = xr_instance.string_to_path(
                "/user/eyes_ext/input/gaze_ext/pose",
            )?;
            xr_instance.suggest_interaction_profile_bindings(
                profile,
                &[xr::Binding::new(&action, gaze_path)],
            )?;
            Some(action)
        } else {
            println!("Eye-gaze extension unavailable; using uniform gaze-independent rendering.");
            None
        };

        let left_grip_pose_path = xr_instance.string_to_path("/user/hand/left/input/grip/pose")?;
        let right_grip_pose_path = xr_instance.string_to_path("/user/hand/right/input/grip/pose")?;
        let left_squeeze_path = xr_instance.string_to_path("/user/hand/left/input/squeeze/value")?;
        let right_squeeze_path = xr_instance.string_to_path("/user/hand/right/input/squeeze/value")?;
        let left_thumbstick_path = xr_instance.string_to_path("/user/hand/left/input/thumbstick")?;
        let right_thumbstick_path = xr_instance.string_to_path("/user/hand/right/input/thumbstick")?;

        for profile_name in [
            "/interaction_profiles/oculus/touch_controller",
            "/interaction_profiles/valve/index_controller",
        ] {
            let profile = xr_instance.string_to_path(profile_name)?;
            xr_instance.suggest_interaction_profile_bindings(
                profile,
                &[
                    xr::Binding::new(&left_hand_pose, left_grip_pose_path),
                    xr::Binding::new(&right_hand_pose, right_grip_pose_path),
                    xr::Binding::new(&left_grip, left_squeeze_path),
                    xr::Binding::new(&right_grip, right_squeeze_path),
                    xr::Binding::new(&left_stick, left_thumbstick_path),
                    xr::Binding::new(&right_stick, right_thumbstick_path),
                ],
            )?;
        }
        session.attach_action_sets(&[&action_set])?;

        let view_configs = xr_instance.enumerate_view_configuration_views(system, VIEW_TYPE)?;
        if view_configs.len() != 2 {
            return Err(other_error(&format!(
                "AstraVR's first renderer currently expects 2 stereo views; runtime reported {}.",
                view_configs.len()
            )));
        }

        let supported_formats = session.enumerate_swapchain_formats()?;
        let candidates = [
            vk::Format::R8G8B8A8_SRGB,
            vk::Format::B8G8R8A8_SRGB,
            vk::Format::R8G8B8A8_UNORM,
            vk::Format::B8G8R8A8_UNORM,
        ];
        let color_format = candidates
            .into_iter()
            .find(|format| supported_formats.contains(&(format.as_raw() as u32)))
            .ok_or_else(|| other_error("The runtime exposes no supported 8-bit RGBA/BGRA swapchain format."))?;

        let attachment = vk::AttachmentDescription::default()
            .format(color_format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
        let depth_attachment = vk::AttachmentDescription::default()
            .format(vk::Format::D32_SFLOAT)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::DONT_CARE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
        let depth_reference = vk::AttachmentReference {
            attachment: 1,
            layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
        };
        let color_reference = vk::AttachmentReference {
            attachment: 0,
            layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
        };
        let subpass = vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(std::slice::from_ref(&color_reference))
            .depth_stencil_attachment(&depth_reference);
        let dependency = vk::SubpassDependency {
            src_subpass: vk::SUBPASS_EXTERNAL,
            dst_subpass: 0,
            src_stage_mask: vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            dst_stage_mask: vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            dst_access_mask: vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            ..Default::default()
        };
        let render_pass = unsafe {
            vk_device.create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&[attachment, depth_attachment])
                    .subpasses(std::slice::from_ref(&subpass))
                    .dependencies(std::slice::from_ref(&dependency)),
                None,
            )?
        };

        // Compile the embedded WGSL diagnostic primitive to SPIR-V and create
        // a real Vulkan graphics pipeline for both eye swapchains.
        let pipeline_layout = unsafe {
            vk_device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default(),
                None,
            )?
        };
        let vertex_spirv = compile_wgsl_stage(
            DIAGNOSTIC_SHADER,
            naga::ShaderStage::Vertex,
            "vs_main",
        )?;
        let fragment_spirv = compile_wgsl_stage(
            DIAGNOSTIC_SHADER,
            naga::ShaderStage::Fragment,
            "fs_main",
        )?;
        let vertex_module = unsafe {
            vk_device.create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&vertex_spirv),
                None,
            )?
        };
        let fragment_module = unsafe {
            vk_device.create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&fragment_spirv),
                None,
            )?
        };
        let shader_entry = CStr::from_bytes_with_nul(b"main\0")?;
        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vertex_module)
                .name(shader_entry),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(fragment_module)
                .name(shader_entry),
        ];
        let vertex_bindings = [vk::VertexInputBindingDescription {
            binding: 0,
            stride: std::mem::size_of::<GpuVertex>() as u32,
            input_rate: vk::VertexInputRate::VERTEX,
        }];
        let vertex_attributes = [
            vk::VertexInputAttributeDescription {
                location: 0,
                binding: 0,
                format: vk::Format::R32G32B32_SFLOAT,
                offset: 0,
            },
            vk::VertexInputAttributeDescription {
                location: 1,
                binding: 0,
                format: vk::Format::R32G32B32_SFLOAT,
                offset: 12,
            },
        ];
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&vertex_bindings)
            .vertex_attribute_descriptions(&vertex_attributes);
        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let viewport_state = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .line_width(1.0);
        let multisample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let blend = vk::PipelineColorBlendStateCreateInfo::default()
            .attachments(&blend_attachments);
        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(vk::CompareOp::LESS)
            .min_depth_bounds(0.0)
            .max_depth_bounds(1.0);
        let dynamic_states = [
            vk::DynamicState::VIEWPORT,
            vk::DynamicState::SCISSOR,
        ];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default()
            .dynamic_states(&dynamic_states);
        let pipeline_info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state)
            .rasterization_state(&rasterization)
            .multisample_state(&multisample)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(pipeline_layout)
            .render_pass(render_pass)
            .subpass(0);
        let graphics_pipeline = unsafe {
            vk_device.create_graphics_pipelines(
                vk::PipelineCache::null(),
                std::slice::from_ref(&pipeline_info),
                None,
            )
            .map_err(|(_, error)| other_error(&format!("Vulkan graphics pipeline creation failed: {error:?}")))?
            .into_iter()
            .next()
            .ok_or_else(|| other_error("Vulkan returned no graphics pipeline."))?
        };
        unsafe {
            vk_device.destroy_shader_module(vertex_module, None);
            vk_device.destroy_shader_module(fragment_module, None);
        }

        let left_extent = vk::Extent2D {
            width: view_configs[0].recommended_image_rect_width,
            height: view_configs[0].recommended_image_rect_height,
        };
        let right_extent = vk::Extent2D {
            width: view_configs[1].recommended_image_rect_width,
            height: view_configs[1].recommended_image_rect_height,
        };
        let mut left = create_eye_swapchain(
            &session, &vk_device, &memory_properties, render_pass, color_format, left_extent,
        )?;
        let mut right = create_eye_swapchain(
            &session, &vk_device, &memory_properties, render_pass, color_format, right_extent,
        )?;

        let command_pool = unsafe {
            vk_device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(queue_family_index)
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )?
        };
        let command_buffers = unsafe {
            vk_device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(command_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?
        };
        let command_buffer = command_buffers[0];
        let space = session.create_reference_space(
            xr::ReferenceSpaceType::LOCAL,
            xr::Posef::IDENTITY,
        )?;

        let left_hand_space = left_hand_pose.create_space(
            &session, xr::Path::NULL, xr::Posef::IDENTITY,
        )?;
        let right_hand_space = right_hand_pose.create_space(
            &session, xr::Path::NULL, xr::Posef::IDENTITY,
        )?;

        let eye_gaze_space = eye_gaze_pose
            .as_ref()
            .map(|action| action.create_space(&session, xr::Path::NULL, xr::Posef::IDENTITY))
            .transpose()?;

        // Initial physical test room: floor, a low block and a climbable wall.
        // Scene meshes will be rendered by the next Vulkan scene-pipeline milestone.
        let mut physics_world = PhysicsWorld::new();
        physics_world.add_static_box(
            Vec3::new(0.0, -0.1, 0.0),
            Vec3::new(12.0, 0.1, 12.0),
            0.85,
        );
        physics_world.add_static_box(
            Vec3::new(0.0, 0.35, -1.3),
            Vec3::new(0.7, 0.35, 0.25),
            0.8,
        );
        physics_world.add_static_box(
            Vec3::new(1.6, 1.1, -1.8),
            Vec3::new(0.12, 1.1, 1.4),
            0.9,
        );
        // A small generic test sphere exercises hand-relative grabs and physics release.
        // It is intentionally a neutral prop, not a weapon or weapon accessory.
        let prop_spawn = Vec3::new(0.0, 1.05, -0.52);
        let prop_body = physics_world.add_dynamic_ball(prop_spawn, 0.075, 0.9, 0.12);
        let mut prop_grabbable = Grabbable::new(RigidPose {
            position: prop_spawn,
            rotation: Quat::IDENTITY,
        });
        let mut previous_prop_hand_position: Option<Vec3> = None;

        // Tracked finger-joint collision proxies. These kinematic spheres are updated
        // from the spring rig each frame and can make contact with ordinary dynamic props.
        let mut left_finger_bodies = Vec::with_capacity(FINGER_COUNT * (JOINTS_PER_FINGER + 1));
        let mut right_finger_bodies = Vec::with_capacity(FINGER_COUNT * (JOINTS_PER_FINGER + 1));
        for _ in 0..(FINGER_COUNT * (JOINTS_PER_FINGER + 1)) {
            left_finger_bodies.push(
                physics_world.add_kinematic_ball(Vec3::new(0.0, -10.0, 0.0), 0.011),
            );
            right_finger_bodies.push(
                physics_world.add_kinematic_ball(Vec3::new(0.0, -10.0, 0.0), 0.011),
            );
        }

        physics_world.step(1.0 / 90.0);

        let mut player_position: Option<Vec3> = None;
        let mut player_spawn: Option<Vec3> = None;
        let mut player_vertical_velocity = 0.0_f32;
        let mut climb_anchors = ClimbAnchors::default();
        let mut last_physics_tick = Instant::now();

        println!("AstraVR stereo test plate ready. Press Ctrl+C in this console to exit.");
        let mut events = xr::EventDataBuffer::new();
        let mut session_running = false;
        let mut last_input_log = Instant::now();
        let mut left_fingers = FingerHand::default();
        let mut right_fingers = FingerHand::default();
        'main: loop {
            while let Some(event) = xr_instance.poll_event(&mut events)? {
                match event {
                    xr::Event::SessionStateChanged(changed) => match changed.state() {
                        xr::SessionState::READY => {
                            session.begin(VIEW_TYPE)?;
                            session_running = true;
                            println!("OpenXR session running.");
                        }
                        xr::SessionState::STOPPING => {
                            session.end()?;
                            session_running = false;
                        }
                        xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => {
                            break 'main;
                        }
                        _ => {}
                    },
                    xr::Event::InstanceLossPending(_) => break 'main,
                    _ => {}
                }
            }

            if !session_running {
                std::thread::sleep(Duration::from_millis(40));
                continue;
            }

            let frame_state = frame_waiter.wait()?;
            frame_stream.begin()?;
            if !frame_state.should_render {
                frame_stream.end(frame_state.predicted_display_time, blend_mode, &[])?;
                continue;
            }

            let (_, located_views) = session.locate_views(
                VIEW_TYPE,
                frame_state.predicted_display_time,
                &space,
            )?;
            if located_views.len() != 2 {
                frame_stream.end(frame_state.predicted_display_time, blend_mode, &[])?;
                continue;
            }
            let body_frame = body_tracking
                .as_ref()
                .and_then(|tracker| tracker.locate(&space, frame_state.predicted_display_time));

            session.sync_actions(&[(&action_set).into()])?;
            let left_pose_active = left_hand_pose.is_active(&session, xr::Path::NULL)?;
            let right_pose_active = right_hand_pose.is_active(&session, xr::Path::NULL)?;
            let left_hand_location = left_hand_space.locate(
                &space, frame_state.predicted_display_time,
            )?;
            let right_hand_location = right_hand_space.locate(
                &space, frame_state.predicted_display_time,
            )?;
            let eye_gaze_location = eye_gaze_space
                .as_ref()
                .map(|gaze_space| gaze_space.locate(&space, frame_state.predicted_display_time))
                .transpose()?;
            let left_grip_state = left_grip.state(&session, xr::Path::NULL)?;
            let right_grip_state = right_grip.state(&session, xr::Path::NULL)?;
            let left_stick_state = left_stick.state(&session, xr::Path::NULL)?;
            let right_stick_state = right_stick.state(&session, xr::Path::NULL)?;

            let (left_hand_joints, right_hand_joints) = if let Some((left_tracker, right_tracker)) = &hand_trackers {
                (
                    space.locate_hand_joints(left_tracker, frame_state.predicted_display_time)?,
                    space.locate_hand_joints(right_tracker, frame_state.predicted_display_time)?,
                )
            } else {
                (None, None)
            };

            let left_pinch = pinch_grip(left_hand_joints.as_ref());
            let right_pinch = pinch_grip(right_hand_joints.as_ref());
            let left_grip_value = if left_grip_state.is_active {
                left_grip_state.current_state
            } else {
                left_pinch.unwrap_or(0.0)
            };
            let right_grip_value = if right_grip_state.is_active {
                right_grip_state.current_state
            } else {
                right_pinch.unwrap_or(0.0)
            };
            left_fingers.set_grip_target(left_grip_value);
            right_fingers.set_grip_target(right_grip_value);
            left_fingers.step(1.0 / 90.0);
            right_fingers.step(1.0 / 90.0);

            // Fixed-size kinematic player capsule driven by head-relative stick input.
            let frame_dt = last_physics_tick.elapsed().as_secs_f32().clamp(1.0 / 240.0, 1.0 / 30.0);
            last_physics_tick = Instant::now();
            let head_position = Vec3::new(
                located_views[0].pose.position.x,
                located_views[0].pose.position.y,
                located_views[0].pose.position.z,
            );
            if player_position.is_none() {
                let spawn = head_position - Vec3::Y * 0.82;
                player_position = Some(spawn);
                player_spawn = Some(spawn);
            }

            let mut player = player_position.unwrap_or(Vec3::new(0.0, 0.82, 0.0));
            let spawn = player_spawn.unwrap_or(player);
            let current_player_offset = player - spawn;

            let head_orientation = Quat::from_xyzw(
                located_views[0].pose.orientation.x,
                located_views[0].pose.orientation.y,
                located_views[0].pose.orientation.z,
                located_views[0].pose.orientation.w,
            ).normalize();
            let forward = (head_orientation * Vec3::NEG_Z).with_y(0.0).normalize_or_zero();
            let move_right = forward.cross(Vec3::Y).normalize_or_zero();
            let stick_x = if left_stick_state.is_active { left_stick_state.current_state.x } else { 0.0 };
            let stick_y = if left_stick_state.is_active { left_stick_state.current_state.y } else { 0.0 };
            let mut desired_move = (move_right * stick_x + forward * stick_y).clamp_length_max(1.0)
                * (1.8 * frame_dt);

            if !player_vertical_velocity.is_finite() {
                player_vertical_velocity = 0.0;
            }
            player_vertical_velocity = (player_vertical_velocity - 9.81 * frame_dt).max(-12.0);
            desired_move.y = player_vertical_velocity * frame_dt;

            let left_hand_stage = Vec3::new(
                left_hand_location.pose.position.x,
                left_hand_location.pose.position.y,
                left_hand_location.pose.position.z,
            ) + current_player_offset;
            let right_hand_stage = Vec3::new(
                right_hand_location.pose.position.x,
                right_hand_location.pose.position.y,
                right_hand_location.pose.position.z,
            ) + current_player_offset;

            let left_hand_valid = left_pose_active
                && left_hand_location.location_flags.contains(
                    xr::SpaceLocationFlags::POSITION_VALID
                );
            let right_hand_valid = right_pose_active
                && right_hand_location.location_flags.contains(
                    xr::SpaceLocationFlags::POSITION_VALID
                );

            let tracked_joint = |index: usize| -> Option<Vec3> {
                body_frame
                    .as_ref()
                    .and_then(|frame| frame.positions.get(index).copied().flatten())
                    .map(|point| point + current_player_offset)
            };

            let left_foot_probe = physics_world
                .closest_surface_contact(player + Vec3::new(-0.12, 0.22, 0.02), 0.30)
                .map(|point| point + Vec3::Y * 0.045)
                .unwrap_or(player + Vec3::new(-0.12, -0.66, 0.02));
            let right_foot_probe = physics_world
                .closest_surface_contact(player + Vec3::new(0.12, 0.22, 0.02), 0.30)
                .map(|point| point + Vec3::Y * 0.045)
                .unwrap_or(player + Vec3::new(0.12, -0.66, 0.02));

            // FB body joint set indices 0..69 are the default upper-body set.
            // The META full-body set appends lower-body joints at 70..83.
            let tracked_pelvis = tracked_joint(1).unwrap_or(player);
            let tracked_chest = tracked_joint(5).unwrap_or(head_position - Vec3::Y * 0.24);
            let tracked_head = tracked_joint(7).unwrap_or(head_position);
            let tracked_left_hand = tracked_joint(19).unwrap_or(left_hand_stage);
            let tracked_right_hand = tracked_joint(45).unwrap_or(right_hand_stage);
            let tracked_left_elbow = tracked_joint(11).unwrap_or(
                (tracked_chest + tracked_left_hand) * 0.5 + Vec3::new(0.0, 0.0, 0.12)
            );
            let tracked_right_elbow = tracked_joint(16).unwrap_or(
                (tracked_chest + tracked_right_hand) * 0.5 + Vec3::new(0.0, 0.0, 0.12)
            );
            let left_ankle_index = 73;
            let right_ankle_index = 80;
            let tracked_left_foot = body_frame
                .as_ref()
                .filter(|frame| frame.full_body)
                .and_then(|_| tracked_joint(left_ankle_index))
                .unwrap_or(left_foot_probe);
            let tracked_right_foot = body_frame
                .as_ref()
                .filter(|frame| frame.full_body)
                .and_then(|_| tracked_joint(right_ankle_index))
                .unwrap_or(right_foot_probe);

            let full_body_pose = solve_full_body(
                FullBodyTargets {
                    pelvis: tracked_pelvis,
                    chest: tracked_chest,
                    head: tracked_head,
                    hands: [tracked_left_hand, tracked_right_hand],
                    feet: [tracked_left_foot, tracked_right_foot],
                    elbow_poles: [tracked_left_elbow, tracked_right_elbow],
                    knee_poles: [
                        tracked_pelvis + Vec3::new(-0.14, -0.38, 0.18),
                        tracked_pelvis + Vec3::new(0.14, -0.38, 0.18),
                    ],
                },
                avatar_bind_lengths.unwrap_or(FullBodyLengths {
                    upper_arm: 0.31,
                    lower_arm: 0.29,
                    upper_leg: 0.46,
                    lower_leg: 0.44,
                    shoulder_width: 0.38,
                    hip_width: 0.26,
                }),
            );
            let retargeted_joints = match (
                avatar_asset.as_ref(),
                avatar_retarget.as_ref(),
                full_body_pose,
            ) {
                (Some(asset), Some(map), Some(pose)) => map.retarget_pose(pose, asset),
                _ => Vec::new(),
            };

            // A loaded humanoid is skinned from live IK joint targets into stage space.
            // The no-avatar path retains a camera-facing diagnostic triangle.
            let frame_vertices = match avatar_asset.as_ref() {
                Some(asset) if !retargeted_joints.is_empty() => {
                    build_skinned_preview_vertices(asset, &retargeted_joints)
                }
                _ => gpu_mesh.cpu_vertices.clone(),
            };
            let frame_vertices = if frame_vertices.len() == gpu_mesh.vertex_count as usize {
                frame_vertices
            } else {
                gpu_mesh.cpu_vertices.clone()
            };

            if last_input_log.elapsed() >= Duration::from_secs(2) {
                match (&body_frame, &full_body_pose) {
                    (Some(frame), Some(pose)) => println!(
                        "Body tracking confidence={:.2} full_body={} IK=valid avatar_targets={} knees=({:.2},{:.2})",
                        frame.confidence,
                        frame.full_body,
                        retargeted_joints.len(),
                        pose.knees[0].y,
                        pose.knees[1].y
                    ),
                    (Some(frame), None) => println!(
                        "Body tracking active (confidence={:.2}) but IK targets need adjustment.",
                        frame.confidence
                    ),
                    (None, _) => println!(
                        "Body tracking inactive; controller hands and foot probes are the active targets."
                    ),
                }
            }

            let left_hand_rotation = Quat::from_xyzw(
                left_hand_location.pose.orientation.x,
                left_hand_location.pose.orientation.y,
                left_hand_location.pose.orientation.z,
                left_hand_location.pose.orientation.w,
            ).normalize();
            let right_hand_rotation = Quat::from_xyzw(
                right_hand_location.pose.orientation.x,
                right_hand_location.pose.orientation.y,
                right_hand_location.pose.orientation.z,
                right_hand_location.pose.orientation.w,
            ).normalize();
            let left_rigid_pose = RigidPose {
                position: left_hand_stage,
                rotation: left_hand_rotation,
            };
            let right_rigid_pose = RigidPose {
                position: right_hand_stage,
                rotation: right_hand_rotation,
            };

            let left_collision_points =
                left_fingers.collision_points(left_rigid_pose.position, left_rigid_pose.rotation);
            for (body, point) in left_finger_bodies
                .iter()
                .zip(left_collision_points.into_iter().flatten())
            {
                let target = if left_hand_valid { point } else { Vec3::new(0.0, -10.0, 0.0) };
                let _ = physics_world.set_kinematic_translation(*body, target);
            }
            let right_collision_points =
                right_fingers.collision_points(right_rigid_pose.position, right_rigid_pose.rotation);
            for (body, point) in right_finger_bodies
                .iter()
                .zip(right_collision_points.into_iter().flatten())
            {
                let target = if right_hand_valid { point } else { Vec3::new(0.0, -10.0, 0.0) };
                let _ = physics_world.set_kinematic_translation(*body, target);
            }

            match prop_grabbable.state {
                GrabState::Free => {
                    let left_can_grab = left_hand_valid
                        && left_grip_value > 0.70
                        && left_hand_stage.distance(prop_grabbable.pose.position) < 0.22;
                    let right_can_grab = right_hand_valid
                        && right_grip_value > 0.70
                        && right_hand_stage.distance(prop_grabbable.pose.position) < 0.22;

                    if left_can_grab && prop_grabbable.grab(0, left_rigid_pose) {
                        previous_prop_hand_position = Some(left_hand_stage);
                        let _ = physics_world.set_linear_velocity(prop_body, Vec3::ZERO);
                        println!("Grabbed generic test prop with left hand.");
                    } else if right_can_grab && prop_grabbable.grab(1, right_rigid_pose) {
                        previous_prop_hand_position = Some(right_hand_stage);
                        let _ = physics_world.set_linear_velocity(prop_body, Vec3::ZERO);
                        println!("Grabbed generic test prop with right hand.");
                    }
                }
                GrabState::Held { hand } => {
                    let (valid, grip, hand_pose, hand_position) = if hand == 0 {
                        (left_hand_valid, left_grip_value, left_rigid_pose, left_hand_stage)
                    } else {
                        (right_hand_valid, right_grip_value, right_rigid_pose, right_hand_stage)
                    };

                    if !valid || grip < 0.25 {
                        let release_velocity = previous_prop_hand_position
                            .map(|previous| ((hand_position - previous) / frame_dt).clamp_length_max(8.0))
                            .unwrap_or(Vec3::ZERO);
                        let _ = prop_grabbable.release(release_velocity, Vec3::ZERO);
                        let _ = physics_world.set_translation(prop_body, prop_grabbable.pose.position);
                        let _ = physics_world.set_linear_velocity(
                            prop_body,
                            prop_grabbable.linear_velocity,
                        );
                        previous_prop_hand_position = None;
                        println!("Released generic test prop; linear velocity={:?}", prop_grabbable.linear_velocity);
                    } else {
                        prop_grabbable.update_held(hand_pose);
                        previous_prop_hand_position = Some(hand_position);
                        let _ = physics_world.set_translation(prop_body, prop_grabbable.pose.position);
                        let _ = physics_world.set_linear_velocity(prop_body, Vec3::ZERO);
                    }
                }
            }

            // Advance the world after the tracked hand proxies and held props have been updated.
            physics_world.step(frame_dt);

            let left_contact = if left_hand_valid && left_grip_value > 0.55 {
                physics_world.closest_surface_contact(left_hand_stage, 0.16)
            } else {
                None
            };
            let right_contact = if right_hand_valid && right_grip_value > 0.55 {
                physics_world.closest_surface_contact(right_hand_stage, 0.16)
            } else {
                None
            };

            let climb_delta = step_climbing(
                &mut climb_anchors,
                [
                    left_hand_valid.then_some(left_hand_stage),
                    right_hand_valid.then_some(right_hand_stage),
                ],
                [left_contact, right_contact],
                [left_grip_value, right_grip_value],
                frame_dt,
                2.8,
            );
            desired_move += climb_delta;

            if let Some(movement) = physics_world.move_player_capsule(
                player,
                0.22,
                0.60,
                desired_move,
                frame_dt,
            ) {
                player += movement.translation;
                if movement.grounded && player_vertical_velocity < 0.0 {
                    player_vertical_velocity = 0.0;
                }
            }
            player_position = Some(player);
            let player_offset = player - spawn;

            if last_input_log.elapsed() >= Duration::from_secs(2) {
                if let Some(gaze) = eye_gaze_location.as_ref() {
                    let gaze_valid = gaze.location_flags.contains(
                        xr::SpaceLocationFlags::POSITION_VALID
                            | xr::SpaceLocationFlags::ORIENTATION_VALID,
                    );
                    if gaze_valid {
                        let gaze_rotation = Quat::from_xyzw(
                            gaze.pose.orientation.x,
                            gaze.pose.orientation.y,
                            gaze.pose.orientation.z,
                            gaze.pose.orientation.w,
                        ).normalize();
                        let gaze_direction = gaze_rotation * Vec3::NEG_Z;
                        println!(
                            "Eye gaze valid: direction=({:.3},{:.3},{:.3})",
                            gaze_direction.x, gaze_direction.y, gaze_direction.z
                        );
                    } else {
                        println!("Eye gaze action exists but pose is not currently valid.");
                    }
                }
                let left_pos = left_hand_location.pose.position;
                let right_pos = right_hand_location.pose.position;
                println!(
                    "Input | L active={} hand-tracked={} grip={:.2} fingers={:.2} stick=({:.2},{:.2}) pos=({:.2},{:.2},{:.2}) | R active={} hand-tracked={} grip={:.2} fingers={:.2} stick=({:.2},{:.2}) pos=({:.2},{:.2},{:.2})",
                    left_pose_active,
                    left_hand_joints.is_some(),
                    left_grip_value,
                    finger_closure(&left_fingers),
                    if left_stick_state.is_active { left_stick_state.current_state.x } else { 0.0 },
                    if left_stick_state.is_active { left_stick_state.current_state.y } else { 0.0 },
                    left_pos.x, left_pos.y, left_pos.z,
                    right_pose_active,
                    right_hand_joints.is_some(),
                    right_grip_value,
                    finger_closure(&right_fingers),
                    if right_stick_state.is_active { right_stick_state.current_state.x } else { 0.0 },
                    if right_stick_state.is_active { right_stick_state.current_state.y } else { 0.0 },
                    right_pos.x, right_pos.y, right_pos.z
                );
                last_input_log = Instant::now();
            }
            // Use each eye's actual OpenXR pose and asymmetric FOV. Imported and skinned
            // avatar positions are already in OpenXR local space; the fallback triangle is a HUD-like plate.
            let preview_model = if avatar_asset.is_some() && !retargeted_joints.is_empty() {
                Mat4::IDENTITY
            } else {
                Mat4::from_translation(Vec3::new(0.0, 1.0, -2.0))
            };
            let left_view_projection = eye_view_projection(
                located_views[0].pose,
                located_views[0].fov,
                player_offset,
            );
            let right_view_projection = eye_view_projection(
                located_views[1].pose,
                located_views[1].fov,
                player_offset,
            );

            // Distinct per-eye palettes make stereo routing and eye ordering easy to inspect.
            unsafe {
                render_eye(
                    &vk_device, queue, render_pass, graphics_pipeline, &gpu_mesh, &frame_vertices,
                    left_view_projection * preview_model, command_buffer, &mut left,
                    [0.035, 0.025, 0.095, 1.0], [0.10, 0.78, 0.96, 1.0],
                )?;
                render_eye(
                    &vk_device, queue, render_pass, graphics_pipeline, &gpu_mesh, &frame_vertices,
                    right_view_projection * preview_model, command_buffer, &mut right,
                    [0.015, 0.075, 0.085, 1.0], [0.98, 0.56, 0.12, 1.0],
                )?;
            }

            let left_rect = xr::Rect2Di {
                offset: xr::Offset2Di { x: 0, y: 0 },
                extent: xr::Extent2Di {
                    width: left_extent.width as i32,
                    height: left_extent.height as i32,
                },
            };
            let right_rect = xr::Rect2Di {
                offset: xr::Offset2Di { x: 0, y: 0 },
                extent: xr::Extent2Di {
                    width: right_extent.width as i32,
                    height: right_extent.height as i32,
                },
            };
            let mut left_view_pose = located_views[0].pose;
            left_view_pose.position.x += player_offset.x;
            left_view_pose.position.y += player_offset.y;
            left_view_pose.position.z += player_offset.z;
            let mut right_view_pose = located_views[1].pose;
            right_view_pose.position.x += player_offset.x;
            right_view_pose.position.y += player_offset.y;
            right_view_pose.position.z += player_offset.z;

            let projection_views = [
                xr::CompositionLayerProjectionView::new()
                    .pose(left_view_pose)
                    .fov(located_views[0].fov)
                    .sub_image(
                        xr::SwapchainSubImage::new()
                            .swapchain(&left.handle)
                            .image_array_index(0)
                            .image_rect(left_rect),
                    ),
                xr::CompositionLayerProjectionView::new()
                    .pose(right_view_pose)
                    .fov(located_views[1].fov)
                    .sub_image(
                        xr::SwapchainSubImage::new()
                            .swapchain(&right.handle)
                            .image_array_index(0)
                            .image_rect(right_rect),
                    ),
            ];
            let projection = xr::CompositionLayerProjection::new()
                .space(&space)
                .views(&projection_views);
            frame_stream.end(
                frame_state.predicted_display_time,
                blend_mode,
                &[&projection],
            )?;
        }

        // Destroy OpenXR objects before Vulkan resources they reference.
        let EyeSwapchain { handle: left_handle, buffers: left_buffers, .. } = left;
        let EyeSwapchain { handle: right_handle, buffers: right_buffers, .. } = right;
        drop((
            left_handle,
            right_handle,
            space,
            session,
            frame_waiter,
            frame_stream,
            hand_trackers,
            body_tracking,
            eye_gaze_space,
            eye_gaze_pose,
            physics_world,
            prop_grabbable,
            avatar_asset,
            avatar_retarget,
            fsr_runtime,
            xr_instance,
        ));

        unsafe {
            vk_device.queue_wait_idle(queue)?;
            for buffer in left_buffers.into_iter().chain(right_buffers) {
                vk_device.destroy_framebuffer(buffer.framebuffer, None);
                vk_device.destroy_image_view(buffer.view, None);
                vk_device.destroy_image_view(buffer.depth_view, None);
                vk_device.destroy_image(buffer.depth_image, None);
                vk_device.free_memory(buffer.depth_memory, None);
            }
            vk_device.destroy_buffer(gpu_mesh.buffer, None);
            vk_device.free_memory(gpu_mesh.memory, None);
            vk_device.destroy_pipeline(graphics_pipeline, None);
            vk_device.destroy_pipeline_layout(pipeline_layout, None);
            vk_device.destroy_command_pool(command_pool, None);
            vk_device.destroy_render_pass(render_pass, None);
            vk_device.destroy_device(None);
            vk_instance.destroy_instance(None);
        }
        println!("AstraVR exited cleanly.");
        Ok(())
    }

    fn eye_view_projection(
        pose: xr::Posef,
        fov: xr::Fovf,
        player_offset: Vec3,
    ) -> Mat4 {
        let camera_position = Vec3::new(
            pose.position.x,
            pose.position.y,
            pose.position.z,
        ) + player_offset;
        let camera_rotation = Quat::from_xyzw(
            pose.orientation.x,
            pose.orientation.y,
            pose.orientation.z,
            pose.orientation.w,
        ).normalize();
        let world_from_view = Mat4::from_rotation_translation(camera_rotation, camera_position);
        let view = world_from_view.inverse();

        let left = fov.angle_left.tan();
        let right = fov.angle_right.tan();
        let down = fov.angle_down.tan();
        let up = fov.angle_up.tan();
        let width = (right - left).max(1.0e-4);
        let height = (up - down).max(1.0e-4);
        let near = 0.05_f32;
        let far = 100.0_f32;

        // Vulkan clip-space depth is [0, 1] and the Y axis is flipped for image-space rows.
        let projection = Mat4::from_cols(
            Vec4::new(2.0 / width, 0.0, 0.0, 0.0),
            Vec4::new(0.0, -2.0 / height, 0.0, 0.0),
            Vec4::new(
                (right + left) / width,
                -(up + down) / height,
                far / (near - far),
                -1.0,
            ),
            Vec4::new(0.0, 0.0, (near * far) / (near - far), 0.0),
        );

        projection * view
    }

    fn create_eye_swapchain(
        session: &xr::Session<xr::Vulkan>,
        device: &Device,
        memory_properties: &vk::PhysicalDeviceMemoryProperties,
        render_pass: vk::RenderPass,
        format: vk::Format,
        extent: vk::Extent2D,
    ) -> Result<EyeSwapchain, Box<dyn Error>> {
        let handle = session.create_swapchain(&xr::SwapchainCreateInfo {
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                | xr::SwapchainUsageFlags::SAMPLED,
            format: format.as_raw() as u32,
            sample_count: 1,
            width: extent.width,
            height: extent.height,
            face_count: 1,
            array_size: 1,
            mip_count: 1,
        })?;

        let images = handle.enumerate_images()?;
        let mut buffers = Vec::with_capacity(images.len());
        for image in images {
            let image = vk::Image::from_raw(image);
            let view = unsafe {
                device.create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(format)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                    None,
                )?
            };
            let depth_image = unsafe {
                device.create_image(
                    &vk::ImageCreateInfo::default()
                        .image_type(vk::ImageType::TYPE_2D)
                        .format(vk::Format::D32_SFLOAT)
                        .extent(vk::Extent3D {
                            width: extent.width,
                            height: extent.height,
                            depth: 1,
                        })
                        .mip_levels(1)
                        .array_layers(1)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .tiling(vk::ImageTiling::OPTIMAL)
                        .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)
                        .sharing_mode(vk::SharingMode::EXCLUSIVE)
                        .initial_layout(vk::ImageLayout::UNDEFINED),
                    None,
                )?
            };
            let depth_requirements = unsafe { device.get_image_memory_requirements(depth_image) };
            let depth_memory_type = (0..memory_properties.memory_type_count)
                .find(|index| {
                    (depth_requirements.memory_type_bits & (1 << index)) != 0
                        && memory_properties.memory_types[*index as usize]
                            .property_flags
                            .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
                })
                .or_else(|| {
                    (0..memory_properties.memory_type_count).find(|index| {
                        (depth_requirements.memory_type_bits & (1 << index)) != 0
                    })
                })
                .ok_or_else(|| other_error("No compatible Vulkan memory type for depth attachment."))?;
            let depth_memory = unsafe {
                device.allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(depth_requirements.size)
                        .memory_type_index(depth_memory_type),
                    None,
                )?
            };
            if let Err(error) = unsafe { device.bind_image_memory(depth_image, depth_memory, 0) } {
                unsafe {
                    device.free_memory(depth_memory, None);
                    device.destroy_image(depth_image, None);
                    device.destroy_image_view(view, None);
                }
                return Err(error.into());
            }
            let depth_view = unsafe {
                device.create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(depth_image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(vk::Format::D32_SFLOAT)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::DEPTH,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                    None,
                )?
            };
            let framebuffer_attachments = [view, depth_view];
            let framebuffer = unsafe {
                device.create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(render_pass)
                        .attachments(&framebuffer_attachments)
                        .width(extent.width)
                        .height(extent.height)
                        .layers(1),
                    None,
                )?
            };
            buffers.push(FrameBuffer {
                framebuffer,
                view,
                depth_image,
                depth_memory,
                depth_view,
            });
        }

        Ok(EyeSwapchain { handle, extent, buffers })
    }

    unsafe fn render_eye(
        device: &Device,
        queue: vk::Queue,
        render_pass: vk::RenderPass,
        graphics_pipeline: vk::Pipeline,
        gpu_mesh: &GpuMesh,
        frame_vertices: &[GpuVertex],
        model_view_projection: Mat4,
        command_buffer: vk::CommandBuffer,
        eye: &mut EyeSwapchain,
        background: [f32; 4],
        accent: [f32; 4],
    ) -> Result<(), Box<dyn Error>> {
        let image_index = eye.handle.acquire_image()?;
        eye.handle.wait_image(xr::Duration::INFINITE)?;

        device.reset_command_buffer(command_buffer, vk::CommandBufferResetFlags::empty())?;
        device.begin_command_buffer(
            command_buffer,
            &vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
        )?;

        let clear_values = [
            vk::ClearValue {
                color: vk::ClearColorValue { float32: background },
            },
            vk::ClearValue {
                depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 },
            },
        ];
        device.cmd_begin_render_pass(
            command_buffer,
            &vk::RenderPassBeginInfo::default()
                .render_pass(render_pass)
                .framebuffer(eye.buffers[image_index as usize].framebuffer)
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: eye.extent,
                })
                .clear_values(&clear_values),
            vk::SubpassContents::INLINE,
        );

        let w = eye.extent.width as i32;
        let h = eye.extent.height as i32;
        let panel = vk::Rect2D {
            offset: vk::Offset2D { x: w / 6, y: h / 5 },
            extent: vk::Extent2D {
                width: (w * 2 / 3) as u32,
                height: (h * 3 / 5) as u32,
            },
        };
        let panel_attachment = vk::ClearAttachment {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            color_attachment: 0,
            clear_value: vk::ClearValue {
                color: vk::ClearColorValue { float32: [0.82, 0.85, 0.90, 1.0] },
            },
        };
        device.cmd_clear_attachments(
            command_buffer,
            std::slice::from_ref(&panel_attachment),
            &[vk::ClearRect { rect: panel, base_array_layer: 0, layer_count: 1 }],
        );

        let header = vk::Rect2D {
            offset: vk::Offset2D { x: panel.offset.x, y: panel.offset.y },
            extent: vk::Extent2D {
                width: panel.extent.width,
                height: (h / 28).max(2) as u32,
            },
        };
        let accent_attachment = vk::ClearAttachment {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            color_attachment: 0,
            clear_value: vk::ClearValue {
                color: vk::ClearColorValue { float32: accent },
            },
        };
        device.cmd_clear_attachments(
            command_buffer,
            std::slice::from_ref(&accent_attachment),
            &[vk::ClearRect { rect: header, base_array_layer: 0, layer_count: 1 }],
        );

        let centerline = vk::Rect2D {
            offset: vk::Offset2D {
                x: panel.offset.x + panel.extent.width as i32 / 2 - (w / 180).max(1),
                y: panel.offset.y + panel.extent.height as i32 / 4,
            },
            extent: vk::Extent2D {
                width: (w / 90).max(2) as u32,
                height: (panel.extent.height / 2) as u32,
            },
        };
        device.cmd_clear_attachments(
            command_buffer,
            std::slice::from_ref(&accent_attachment),
            &[vk::ClearRect { rect: centerline, base_array_layer: 0, layer_count: 1 }],
        );

        let marker = vk::Rect2D {
            offset: vk::Offset2D {
                x: panel.offset.x + panel.extent.width as i32 / 10,
                y: panel.offset.y + panel.extent.height as i32 * 4 / 5,
            },
            extent: vk::Extent2D {
                width: (panel.extent.width / 5) as u32,
                height: (h / 60).max(2) as u32,
            },
        };
        device.cmd_clear_attachments(
            command_buffer,
            std::slice::from_ref(&accent_attachment),
            &[vk::ClearRect { rect: marker, base_array_layer: 0, layer_count: 1 }],
        );

        if frame_vertices.len() != gpu_mesh.vertex_count as usize {
            return Err(other_error("Per-frame skinned vertex count does not match the allocated Vulkan buffer."));
        }
        let byte_size = (frame_vertices.len() * std::mem::size_of::<GpuVertex>()) as u64;
        let mapped = device.map_memory(
            gpu_mesh.memory,
            0,
            byte_size,
            vk::MemoryMapFlags::empty(),
        )?;
        let destination = mapped as *mut GpuVertex;
        for (index, vertex) in frame_vertices.iter().enumerate() {
            let local = Vec4::new(
                vertex.position[0],
                vertex.position[1],
                vertex.position[2],
                1.0,
            );
            let clip = model_view_projection * local;
            let position = if clip.w.is_finite() && clip.w > 1.0e-5 {
                [clip.x / clip.w, clip.y / clip.w, clip.z / clip.w]
            } else {
                [2.0, 2.0, 2.0]
            };
            destination.add(index).write(GpuVertex {
                position,
                color: vertex.color,
            });
        }
        device.unmap_memory(gpu_mesh.memory);

        let viewport = vk::Viewport {
            x: 0.0,
            y: 0.0,
            width: eye.extent.width as f32,
            height: eye.extent.height as f32,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        let scissor = vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: eye.extent,
        };
        device.cmd_set_viewport(command_buffer, 0, std::slice::from_ref(&viewport));
        device.cmd_set_scissor(command_buffer, 0, std::slice::from_ref(&scissor));
        device.cmd_bind_pipeline(
            command_buffer,
            vk::PipelineBindPoint::GRAPHICS,
            graphics_pipeline,
        );
        device.cmd_bind_vertex_buffers(
            command_buffer,
            0,
            std::slice::from_ref(&gpu_mesh.buffer),
            &[0],
        );
        device.cmd_draw(command_buffer, gpu_mesh.vertex_count, 1, 0, 0);
        device.cmd_end_render_pass(command_buffer);
        device.end_command_buffer(command_buffer)?;
        let submit = [vk::SubmitInfo::default().command_buffers(std::slice::from_ref(&command_buffer))];
        device.queue_submit(queue, &submit, vk::Fence::null())?;
        device.queue_wait_idle(queue)?;
        eye.handle.release_image()?;
        Ok(())
    }

    const DIAGNOSTIC_SHADER: &str = r#"
struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
}

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.position = vec4<f32>(input.position, 1.0);
    output.color = input.color;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(input.color, 1.0);
}
"#;

    fn build_preview_vertices(asset: Option<&FbxAsset>) -> Vec<GpuVertex> {
        const MAX_PREVIEW_VERTICES: usize = 1_000_000;
        let Some(asset) = asset else {
            return vec![
                GpuVertex { position: [-0.62, -0.55, 0.0], color: [0.10, 0.88, 0.98] },
                GpuVertex { position: [0.62, -0.55, 0.0], color: [0.98, 0.48, 0.18] },
                GpuVertex { position: [0.0, 0.62, 0.0], color: [0.28, 0.90, 0.42] },
            ];
        };

        let Some(first) = asset.meshes.iter().flat_map(|mesh| mesh.vertices.iter()).next() else {
            return build_preview_vertices(None);
        };
        let mut min = Vec3::from_array(first.position);
        let mut max = min;
        for vertex in asset.meshes.iter().flat_map(|mesh| mesh.vertices.iter()).take(MAX_PREVIEW_VERTICES) {
            let point = Vec3::from_array(vertex.position);
            min = min.min(point);
            max = max.max(point);
        }

        let center = (min + max) * 0.5;
        let scale = 1.35 / (max - min).max_element().max(0.001);
        let mut output = Vec::with_capacity(
            asset.meshes.iter().map(|mesh| mesh.vertices.len()).sum::<usize>().min(MAX_PREVIEW_VERTICES)
        );
        for vertex in asset.meshes.iter().flat_map(|mesh| mesh.vertices.iter()).take(MAX_PREVIEW_VERTICES) {
            let point = (Vec3::from_array(vertex.position) - center) * scale;
            let normal = Vec3::from_array(vertex.normal).normalize_or_zero();
            let light = (0.35 + 0.65 * normal.dot(Vec3::new(-0.3, 0.8, 0.5).normalize()).abs())
                .clamp(0.25, 1.0);
            output.push(GpuVertex {
                position: point.to_array(),
                color: [
                    (0.62 * light).clamp(0.0, 1.0),
                    (0.72 * light).clamp(0.0, 1.0),
                    (0.88 * light).clamp(0.0, 1.0),
                ],
            });
        }
        if output.is_empty() || output.len() % 3 != 0 {
            return build_preview_vertices(None);
        }
        output
    }

    fn build_skinned_preview_vertices(
        asset: &FbxAsset,
        retargeted_joints: &[RetargetedJoint],
    ) -> Vec<GpuVertex> {
        const MAX_PREVIEW_VERTICES: usize = 1_000_000;
        let mut output = Vec::new();
        let capacity = asset.meshes.iter()
            .map(|mesh| mesh.vertices.len())
            .sum::<usize>()
            .min(MAX_PREVIEW_VERTICES);
        output.reserve(capacity);

        for (mesh_index, mesh) in asset.meshes.iter().enumerate() {
            if output.len() >= MAX_PREVIEW_VERTICES {
                break;
            }
            let Some(skinned_positions) = skin_mesh_positions(asset, mesh_index, retargeted_joints) else {
                continue;
            };
            for (vertex, position) in mesh.vertices.iter().zip(skinned_positions) {
                if output.len() >= MAX_PREVIEW_VERTICES {
                    break;
                }
                let normal = Vec3::from_array(vertex.normal).normalize_or_zero();
                let light = (0.35 + 0.65 * normal.dot(Vec3::new(-0.3, 0.8, 0.5).normalize()).abs())
                    .clamp(0.25, 1.0);
                output.push(GpuVertex {
                    position: position.to_array(),
                    color: [
                        (0.62 * light).clamp(0.0, 1.0),
                        (0.72 * light).clamp(0.0, 1.0),
                        (0.88 * light).clamp(0.0, 1.0),
                    ],
                });
            }
        }

        if output.is_empty() || output.len() % 3 != 0 {
            build_preview_vertices(None)
        } else {
            output
        }
    }

    unsafe fn create_preview_gpu_mesh(
        device: &Device,
        memory_properties: &vk::PhysicalDeviceMemoryProperties,
        asset: Option<&FbxAsset>,
    ) -> Result<GpuMesh, Box<dyn Error>> {
        let vertices = build_preview_vertices(asset);
        let byte_size = (vertices.len() * std::mem::size_of::<GpuVertex>()) as u64;
        let buffer = device.create_buffer(
            &vk::BufferCreateInfo::default()
                .size(byte_size)
                .usage(vk::BufferUsageFlags::VERTEX_BUFFER)
                .sharing_mode(vk::SharingMode::EXCLUSIVE),
            None,
        )?;
        let requirements = device.get_buffer_memory_requirements(buffer);
        let desired = vk::MemoryPropertyFlags::HOST_VISIBLE
            | vk::MemoryPropertyFlags::HOST_COHERENT;
        let memory_type = (0..memory_properties.memory_type_count)
            .find(|index| {
                (requirements.memory_type_bits & (1 << index)) != 0
                    && memory_properties.memory_types[*index as usize]
                        .property_flags
                        .contains(desired)
            })
            .ok_or_else(|| other_error("No host-visible coherent Vulkan memory type for mesh upload."))?;

        let memory = device.allocate_memory(
            &vk::MemoryAllocateInfo::default()
                .allocation_size(requirements.size)
                .memory_type_index(memory_type),
            None,
        )?;
        if let Err(error) = device.bind_buffer_memory(buffer, memory, 0) {
            device.free_memory(memory, None);
            device.destroy_buffer(buffer, None);
            return Err(error.into());
        }

        let mapped = device.map_memory(memory, 0, byte_size, vk::MemoryMapFlags::empty())?;
        ptr::copy_nonoverlapping(
            vertices.as_ptr() as *const u8,
            mapped as *mut u8,
            byte_size as usize,
        );
        device.unmap_memory(memory);

        Ok(GpuMesh {
            buffer,
            memory,
            vertex_count: vertices.len() as u32,
            cpu_vertices: vertices,
        })
    }

    fn compile_wgsl_stage(
        source: &str,
        stage: naga::ShaderStage,
        entry_point: &str,
    ) -> Result<Vec<u32>, Box<dyn Error>> {
        let module = naga::front::wgsl::parse_str(source)
            .map_err(|error| other_error(&format!("WGSL parse failed: {}", error.emit_to_string(source))))?;
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .map_err(|error| other_error(&format!("WGSL validation failed: {error}")))?;

        let options = naga::back::spv::Options {
            lang_version: (1, 3),
            ..Default::default()
        };
        let pipeline_options = naga::back::spv::PipelineOptions {
            shader_stage: stage,
            entry_point: entry_point.to_owned(),
        };
        let words = naga::back::spv::write_vec(
            &module,
            &info,
            &options,
            Some(&pipeline_options),
        )
        .map_err(|error| other_error(&format!("WGSL SPIR-V generation failed: {error}")))?;
        Ok(words)
    }

    struct BodyTrackingRuntime {
        functions: xr::raw::BodyTrackingFB,
        tracker: xr::sys::BodyTrackerFB,
        joint_count: usize,
        full_body: bool,
    }

    #[derive(Clone, Debug)]
    struct BodyPoseFrame {
        positions: Vec<Option<Vec3>>,
        confidence: f32,
        full_body: bool,
    }

    impl BodyTrackingRuntime {
        fn create(
            entry: &xr::Entry,
            instance: &xr::Instance,
            session: &xr::Session<xr::Vulkan>,
            extension_available: bool,
            full_body_available: bool,
        ) -> Option<Self> {
            if !extension_available {
                println!("XR_FB_body_tracking unavailable; using tracked hands and foot-probe fallback.");
                return None;
            }

            let functions = match unsafe {
                xr::raw::BodyTrackingFB::load(entry, instance.as_raw())
            } {
                Ok(functions) => functions,
                Err(error) => {
                    eprintln!("Could not load body-tracking entry points: {error:?}");
                    return None;
                }
            };

            let full_body = full_body_available;
            let joint_count = if full_body {
                xr::FullBodyJointMETA::COUNT.into_raw() as usize
            } else {
                xr::BodyJointFB::COUNT.into_raw() as usize
            };
            let create_info = xr::sys::BodyTrackerCreateInfoFB {
                ty: xr::sys::BodyTrackerCreateInfoFB::TYPE,
                next: ptr::null(),
                body_joint_set: if full_body {
                    xr::BodyJointSetFB::FULL_BODY_M
                } else {
                    xr::BodyJointSetFB::DEFAULT
                },
            };

            let mut tracker = xr::sys::BodyTrackerFB::NULL;
            let result = unsafe {
                (functions.create_body_tracker)(
                    session.as_raw(),
                    &create_info,
                    &mut tracker,
                )
            };
            if result.into_raw() < 0 {
                eprintln!(
                    "Runtime advertised body tracking but tracker creation failed: {result:?}"
                );
                return None;
            }

            println!(
                "Body tracking active: {joint_count} joints (full_body={full_body})."
            );
            Some(Self {
                functions,
                tracker,
                joint_count,
                full_body,
            })
        }

        fn locate(&self, base_space: &xr::Space, time: xr::Time) -> Option<BodyPoseFrame> {
            let mut raw_joints = vec![
                xr::sys::BodyJointLocationFB::default();
                self.joint_count
            ];
            let locate_info = xr::sys::BodyJointsLocateInfoFB {
                ty: xr::sys::BodyJointsLocateInfoFB::TYPE,
                next: ptr::null(),
                base_space: base_space.as_raw(),
                time,
            };
            let mut locations = xr::sys::BodyJointLocationsFB {
                ty: xr::sys::BodyJointLocationsFB::TYPE,
                next: ptr::null_mut(),
                is_active: false.into(),
                confidence: 0.0,
                joint_count: self.joint_count as u32,
                joint_locations: raw_joints.as_mut_ptr(),
                skeleton_changed_count: 0,
                time,
            };

            let result = unsafe {
                (self.functions.locate_body_joints)(
                    self.tracker,
                    &locate_info,
                    &mut locations,
                )
            };
            if result.into_raw() < 0 || !bool::from(locations.is_active) {
                return None;
            }

            let available = (locations.joint_count as usize).min(raw_joints.len());
            let mut positions = vec![None; self.joint_count];
            for (index, joint) in raw_joints.iter().take(available).enumerate() {
                if joint.location_flags.contains(xr::SpaceLocationFlags::POSITION_VALID) {
                    let position = joint.pose.position;
                    let point = Vec3::new(position.x, position.y, position.z);
                    if point.is_finite() {
                        positions[index] = Some(point);
                    }
                }
            }

            Some(BodyPoseFrame {
                positions,
                confidence: locations.confidence.clamp(0.0, 1.0),
                full_body: self.full_body,
            })
        }
    }

    impl Drop for BodyTrackingRuntime {
        fn drop(&mut self) {
            unsafe {
                let _ = (self.functions.destroy_body_tracker)(self.tracker);
            }
        }
    }

    fn pinch_grip(joints: Option<&xr::HandJointLocations>) -> Option<f32> {
        let joints = joints?;
        let thumb = joints[xr::HandJoint::THUMB_TIP].pose.position;
        let index = joints[xr::HandJoint::INDEX_TIP].pose.position;
        let dx = thumb.x - index.x;
        let dy = thumb.y - index.y;
        let dz = thumb.z - index.z;
        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
        Some((1.0 - distance / 0.085).clamp(0.0, 1.0))
    }

    fn finger_closure(hand: &FingerHand) -> f32 {
        let angles = hand.angles();
        let total: f32 = angles.iter().flatten().sum();
        total / (astravr::hand::FINGER_COUNT * astravr::hand::JOINTS_PER_FINGER) as f32
    }

    fn other_error(message: &str) -> Box<dyn Error> {
        std::io::Error::new(std::io::ErrorKind::Other, message.to_owned()).into()
    }
}
