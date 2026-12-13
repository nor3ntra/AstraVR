//! Optional AMD FSR SDK runtime discovery for Windows Vulkan PCVR.
//!
//! This module loads AMD's signed SDK loader from the application directory and
//! queries the available upscaler providers. It intentionally does not claim FSR
//! is active: a renderer context and per-frame color/depth/motion dispatch are needed
//! before upscaling can be enabled.

use ash::vk;
use libloading::Library;
use std::{
    ffi::{c_char, c_void, CStr},
    ptr,
};

const FFX_API_QUERY_DESC_TYPE_GET_VERSIONS: u64 = 4;
const FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE: u64 = 0x0001_0000;
const FFX_API_RETURN_OK: u32 = 0;
const FSR_LOADER_DLL: &str = "amd_fidelityfx_loader_vk.dll";

#[repr(C)]
struct FfxApiHeader {
    type_id: u64,
    next: *mut FfxApiHeader,
}

#[repr(C)]
struct VkDeviceContext {
    device: vk::Device,
    physical_device: vk::PhysicalDevice,
    device_proc_addr: vk::PFN_vkGetDeviceProcAddr,
}

#[repr(C)]
struct FfxQueryDescGetVersions {
    header: FfxApiHeader,
    create_desc_type: u64,
    device: *mut c_void,
    output_count: *mut u64,
    version_ids: *mut u64,
    version_names: *mut *const c_char,
}

type FfxContext = *mut c_void;
type FfxQueryFn = unsafe extern "C" fn(
    context: *mut FfxContext,
    desc: *mut FfxApiHeader,
) -> u32;

pub struct FsrRuntime {
    _library: Library,
    pub available_versions: Vec<String>,
    pub fsr4_provider_available: bool,
}

impl FsrRuntime {
    /// Load the official AMD Vulkan loader and enumerate upscaler providers for this device.
    ///
    /// Place AMD's signed loader and upscaler effect DLLs next to the executable.
    /// The SDK DLLs are not bundled or downloaded by AstraVR.
    pub fn probe(
        device: vk::Device,
        physical_device: vk::PhysicalDevice,
        device_proc_addr: vk::PFN_vkGetDeviceProcAddr,
    ) -> Result<Self, String> {
        let library = unsafe { Library::new(FSR_LOADER_DLL) }
            .map_err(|error| format!(
                "Could not load {FSR_LOADER_DLL}: {error}. Install the official AMD FSR SDK 2.4 Vulkan loader and matching upscaler DLL beside AstraVR."
            ))?;

        let query: FfxQueryFn = unsafe {
            *library
                .get::<FfxQueryFn>(b"ffxQuery\0")
                .map_err(|error| format!("FSR loader does not export ffxQuery: {error}"))?
        };

        let mut device_context = VkDeviceContext {
            device,
            physical_device,
            device_proc_addr,
        };

        let mut count = 0_u64;
        let mut descriptor = FfxQueryDescGetVersions {
            header: FfxApiHeader {
                type_id: FFX_API_QUERY_DESC_TYPE_GET_VERSIONS,
                next: ptr::null_mut(),
            },
            create_desc_type: FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE,
            device: (&mut device_context as *mut VkDeviceContext).cast(),
            output_count: &mut count,
            version_ids: ptr::null_mut(),
            version_names: ptr::null_mut(),
        };

        let status = unsafe { query(ptr::null_mut(), &mut descriptor.header) };
        if status != FFX_API_RETURN_OK {
            return Err(format!(
                "AMD FSR SDK version query failed with return code {status}; check that both signed Vulkan DLLs match the SDK release."
            ));
        }

        let count = usize::try_from(count)
            .map_err(|_| "AMD FSR SDK returned an invalid provider count.".to_owned())?;
        if count > 64 {
            return Err(format!("AMD FSR SDK returned an implausible provider count: {count}."));
        }

        let mut version_ids = vec![0_u64; count];
        let mut version_names = vec![ptr::null::<c_char>(); count];
        let mut output_count = count as u64;
        descriptor.output_count = &mut output_count;
        descriptor.version_ids = version_ids.as_mut_ptr();
        descriptor.version_names = version_names.as_mut_ptr();

        if count > 0 {
            let status = unsafe { query(ptr::null_mut(), &mut descriptor.header) };
            if status != FFX_API_RETURN_OK {
                return Err(format!(
                    "AMD FSR SDK provider enumeration failed with return code {status}."
                ));
            }
        }

        let available_versions = version_names
            .iter()
            .filter_map(|name| {
                if name.is_null() {
                    None
                } else {
                    Some(unsafe { CStr::from_ptr(*name) }.to_string_lossy().into_owned())
                }
            })
            .collect::<Vec<_>>();
        let fsr4_provider_available = available_versions.iter().any(|name| {
            let lower = name.to_ascii_lowercase();
            lower.contains("4.1") || lower.contains("fsr 4") || lower.contains("upscaling 4")
        });

        Ok(Self {
            _library: library,
            available_versions,
            fsr4_provider_available,
        })
    }
}
