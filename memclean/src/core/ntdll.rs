use std::ffi::c_void;
use std::sync::OnceLock;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

type NtSetSystemInformationFn = unsafe extern "system" fn(
    system_information_class: u32,
    system_information: *const c_void,
    system_information_length: u32,
) -> i32;

type NtQuerySystemInformationFn = unsafe extern "system" fn(
    system_information_class: u32,
    system_information: *mut c_void,
    system_information_length: u32,
    return_length: *mut u32,
) -> i32;

type NtSetTimerResolutionFn = unsafe extern "system" fn(
    desired_resolution: u32,
    set_resolution: u8,
    current_resolution: *mut u32,
) -> i32;

type NtQueryTimerResolutionFn = unsafe extern "system" fn(
    minimum_resolution: *mut u32,
    maximum_resolution: *mut u32,
    current_resolution: *mut u32,
) -> i32;

struct NtdllApi {
    query_sys_info: Option<NtQuerySystemInformationFn>,
    set_sys_info: Option<NtSetSystemInformationFn>,
    set_timer_res: Option<NtSetTimerResolutionFn>,
    query_timer_res: Option<NtQueryTimerResolutionFn>,
}

static NTDLL_API: OnceLock<Option<NtdllApi>> = OnceLock::new();

fn api() -> Option<&'static NtdllApi> {
    NTDLL_API
        .get_or_init(|| unsafe {
            let h_ntdll = GetModuleHandleA(b"ntdll.dll\0".as_ptr());
            if h_ntdll.is_null() {
                return None;
            }
            Some(NtdllApi {
                query_sys_info: GetProcAddress(h_ntdll, b"NtQuerySystemInformation\0".as_ptr())
                    .map(|p| std::mem::transmute(p)),
                set_sys_info: GetProcAddress(h_ntdll, b"NtSetSystemInformation\0".as_ptr())
                    .map(|p| std::mem::transmute(p)),
                set_timer_res: GetProcAddress(h_ntdll, b"NtSetTimerResolution\0".as_ptr())
                    .map(|p| std::mem::transmute(p)),
                query_timer_res: GetProcAddress(h_ntdll, b"NtQueryTimerResolution\0".as_ptr())
                    .map(|p| std::mem::transmute(p)),
            })
        })
        .as_ref()
}

/// Cached direct call to `ntdll!NtQuerySystemInformation`.
pub(crate) unsafe fn nt_query_system_information(
    class: u32,
    info: *mut c_void,
    len: u32,
    ret_len: *mut u32,
) -> Result<i32, String> {
    let f = api()
        .and_then(|a| a.query_sys_info)
        .ok_or_else(|| "Failed to resolve NtQuerySystemInformation in ntdll".to_string())?;
    Ok(f(class, info, len, ret_len))
}

/// Cached direct call to `ntdll!NtSetSystemInformation`.
pub(crate) unsafe fn nt_set_system_information(
    class: u32,
    info: *const c_void,
    len: u32,
) -> Result<i32, String> {
    let f = api()
        .and_then(|a| a.set_sys_info)
        .ok_or_else(|| "Failed to resolve NtSetSystemInformation in ntdll".to_string())?;
    Ok(f(class, info, len))
}

#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
pub struct SystemMemoryListInformation {
    pub zero_page_count: usize,
    pub free_page_count: usize,
    pub modified_page_count: usize,
    pub modified_no_write_page_count: usize,
    pub bad_page_count: usize,
    pub page_count_by_priority: [usize; 8],
    pub repurposed_pages_by_priority: [usize; 8],
    pub modified_page_count_page_file: usize,
}

pub fn query_system_memory_list() -> Result<SystemMemoryListInformation, String> {
    unsafe {
        let mut info = SystemMemoryListInformation::default();
        let mut ret_len = 0u32;
        let status = nt_query_system_information(
            SYSTEM_MEMORY_LIST_INFORMATION,
            &mut info as *mut _ as *mut c_void,
            std::mem::size_of::<SystemMemoryListInformation>() as u32,
            &mut ret_len,
        )?;

        if status >= 0 {
            Ok(info)
        } else {
            Err(format!("NtQuerySystemInformation failed with NTSTATUS: {:#010X}", status))
        }
    }
}

const SYSTEM_MEMORY_LIST_INFORMATION: u32 = 80;

#[repr(u32)]
pub enum MemoryListCommand {
    EmptyWorkingSets = 2,
    FlushModifiedList = 3,
    PurgeStandbyList = 4,
    PurgeLowPriorityStandbyList = 5,
}

fn execute_memory_list_command(command: MemoryListCommand) -> Result<(), String> {
    unsafe {
        let cmd_val = command as u32;
        let status = nt_set_system_information(
            SYSTEM_MEMORY_LIST_INFORMATION,
            &cmd_val as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        )?;

        if status >= 0 {
            Ok(())
        } else {
            Err(format!("NtSetSystemInformation failed with NTSTATUS: {:#010X}", status))
        }
    }
}

pub fn purge_standby_list() -> Result<(), String> {
    execute_memory_list_command(MemoryListCommand::PurgeStandbyList)
}

pub fn purge_low_priority_standby_list() -> Result<(), String> {
    execute_memory_list_command(MemoryListCommand::PurgeLowPriorityStandbyList)
}

pub fn flush_modified_list() -> Result<(), String> {
    execute_memory_list_command(MemoryListCommand::FlushModifiedList)
}

pub fn empty_system_working_sets() -> Result<(), String> {
    execute_memory_list_command(MemoryListCommand::EmptyWorkingSets)
}

pub fn trim_system_file_cache() -> Result<(), String> {
    extern "system" {
        fn SetSystemFileCacheSize(
            minimumfilesize: usize,
            maximumfilesize: usize,
            flags: u32,
        ) -> i32;
    }
    unsafe {
        let res = SetSystemFileCacheSize(usize::MAX, usize::MAX, 0);
        if res != 0 {
            Ok(())
        } else {
            Err("SetSystemFileCacheSize failed".to_string())
        }
    }
}

pub fn set_timer_resolution(desired_100ns: u32, set: bool) -> Result<u32, String> {
    unsafe {
        let nt_set = api()
            .and_then(|a| a.set_timer_res)
            .ok_or_else(|| "Failed to resolve NtSetTimerResolution".to_string())?;
        let mut cur = 0u32;
        let status = nt_set(desired_100ns, if set { 1 } else { 0 }, &mut cur);
        if status >= 0 {
            Ok(cur)
        } else {
            Err(format!("NtSetTimerResolution failed: {:#010X}", status))
        }
    }
}

pub fn query_timer_resolution() -> Result<(u32, u32, u32), String> {
    unsafe {
        let nt_query = api()
            .and_then(|a| a.query_timer_res)
            .ok_or_else(|| "Failed to resolve NtQueryTimerResolution".to_string())?;
        let mut min = 0u32;
        let mut max = 0u32;
        let mut cur = 0u32;
        let status = nt_query(&mut min, &mut max, &mut cur);
        if status >= 0 {
            Ok((min, max, cur))
        } else {
            Err(format!("NtQueryTimerResolution failed: {:#010X}", status))
        }
    }
}