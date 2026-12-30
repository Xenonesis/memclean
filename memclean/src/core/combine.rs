use crate::core::ntdll;
use std::ffi::c_void;

pub const SYSTEM_COMBINE_PHYSICAL_MEMORY_INFORMATION: u32 = 130;

#[repr(C)]
#[derive(Debug, Default)]
pub struct MemoryCombineInformationEx {
    pub handle: *mut c_void,
    pub pages_combined: usize,
    pub flags: u32,
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct CombineResult {
    pub pages_combined: usize,
    pub mb_saved: f32,
}

pub fn combine_physical_memory() -> Result<CombineResult, String> {
    unsafe {
        let mut info = MemoryCombineInformationEx {
            handle: std::ptr::null_mut(),
            pages_combined: 0,
            flags: 0,
        };

        let status = ntdll::nt_set_system_information(
            SYSTEM_COMBINE_PHYSICAL_MEMORY_INFORMATION,
            &mut info as *mut _ as *const c_void,
            std::mem::size_of::<MemoryCombineInformationEx>() as u32,
        )?;

        if status >= 0 {
            let mb = (info.pages_combined as f32 * 4.0) / 1024.0;
            Ok(CombineResult {
                pages_combined: info.pages_combined,
                mb_saved: mb,
            })
        } else if (status as u32) == 0xC0000061 {
            Err("NtSetSystemInformation(130) failed with NTSTATUS: 0xC0000061 (requires Administrator privileges)".to_string())
        } else {
            Err(format!(
                "NtSetSystemInformation(130) failed with NTSTATUS: {:#010X}",
                status
            ))
        }
    }
}
