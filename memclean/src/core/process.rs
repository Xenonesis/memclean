use std::ffi::c_void;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows_sys::Win32::System::ProcessStatus::{K32EmptyWorkingSet, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA,
};

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
}

/// Zero-allocation ToolHelp32 visitor for all user-space processes (`pid > 4`).
pub(crate) fn for_each_user_process<F>(mut f: F) -> Result<(), String>
where
    F: FnMut(u32, &[u16]),
{
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(format!("CreateToolhelp32Snapshot failed: {}", GetLastError()));
        }

        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                if entry.th32ProcessID > 4 {
                    let null_pos = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    f(entry.th32ProcessID, &entry.szExeFile[..null_pos]);
                }

                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }

        CloseHandle(snapshot);
        Ok(())
    }
}

pub fn enumerate_processes() -> Result<Vec<ProcessInfo>, String> {
    let mut list = Vec::with_capacity(128);
    for_each_user_process(|pid, wide_name| {
        list.push(ProcessInfo {
            pid,
            name: String::from_utf16_lossy(wide_name),
        });
    })?;
    Ok(list)
}

pub fn trim_process_working_set(pid: u32) -> Result<(), String> {
    unsafe {
        let handle = OpenProcess(
            PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        );
        if handle.is_null() {
            return Err(format!("OpenProcess({}) failed: {}", pid, GetLastError()));
        }

        let ret = K32EmptyWorkingSet(handle);
        CloseHandle(handle);

        if ret != 0 {
            Ok(())
        } else {
            Err(format!("EmptyWorkingSet({}) failed: {}", pid, GetLastError()))
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProcessMemUsage {
    pub pid: u32,
    pub name: String,
    pub working_set_mb: u64,
}

pub fn get_top_memory_processes(limit: usize) -> Vec<ProcessMemUsage> {
    if limit == 0 {
        return Vec::new();
    }

    let mut top = Vec::<ProcessMemUsage>::with_capacity(limit + 1);
    let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;

    let _ = for_each_user_process(|pid, wide_name| unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if !handle.is_null() {
            let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            if K32GetProcessMemoryInfo(handle, &mut pmc, cb) != 0 {
                let mb = (pmc.WorkingSetSize as u64) >> 20;
                if mb >= 1 && (top.len() < limit || mb > top[limit - 1].working_set_mb) {
                    let pos = top
                        .iter()
                        .position(|item| mb > item.working_set_mb)
                        .unwrap_or(top.len());
                    top.insert(
                        pos,
                        ProcessMemUsage {
                            pid,
                            name: String::from_utf16_lossy(wide_name),
                            working_set_mb: mb,
                        },
                    );
                    if top.len() > limit {
                        top.pop();
                    }
                }
            }
            CloseHandle(handle);
        }
    });

    top
}

const PROCESS_POWER_THROTTLING_CURRENT_VERSION: u32 = 1;
const PROCESS_POWER_THROTTLING_EXECUTION_SPEED: u32 = 0x1;
const PROCESS_POWER_THROTTLING: u32 = 4; // ProcessPowerThrottling in PROCESS_INFORMATION_CLASS

#[repr(C)]
struct ProcessPowerThrottlingState {
    version: u32,
    control_mask: u32,
    state_mask: u32,
}

type SetProcessInformationFn = unsafe extern "system" fn(
    h_process: windows_sys::Win32::Foundation::HANDLE,
    process_information_class: u32,
    process_information: *const c_void,
    process_information_size: u32,
) -> i32;

static SET_PROCESS_INFO_FN: OnceLock<Option<SetProcessInformationFn>> = OnceLock::new();

fn set_process_info_fn() -> Option<SetProcessInformationFn> {
    *SET_PROCESS_INFO_FN.get_or_init(|| unsafe {
        let h_kernel32 = GetModuleHandleA(b"kernel32.dll\0".as_ptr());
        if h_kernel32.is_null() {
            return None;
        }
        GetProcAddress(h_kernel32, b"SetProcessInformation\0".as_ptr())
            .map(|p| std::mem::transmute(p))
    })
}

/// Toggles Windows 11 EcoQoS (Efficiency Mode) execution speed throttling on the target process.
pub fn set_process_eco_qos(pid: u32, enable: bool) -> Result<(), String> {
    let set_proc_info = set_process_info_fn()
        .ok_or_else(|| "SetProcessInformation is not supported on this Windows version".to_string())?;

    unsafe {
        let h_process = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if h_process.is_null() {
            return Err(format!("OpenProcess failed with error: {}", GetLastError()));
        }

        let state = ProcessPowerThrottlingState {
            version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            control_mask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            state_mask: if enable {
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };

        let res = set_proc_info(
            h_process,
            PROCESS_POWER_THROTTLING,
            &state as *const _ as *const c_void,
            std::mem::size_of::<ProcessPowerThrottlingState>() as u32,
        );

        CloseHandle(h_process);

        if res != 0 {
            Ok(())
        } else {
            Err(format!("SetProcessInformation failed with error: {}", GetLastError()))
        }
    }
}

#[cfg(windows)]
pub fn register_autostart(enable: bool) -> Result<(), String> {
    let current_exe = std::env::current_exe().map_err(|e| format!("Failed to get current executable path: {}", e))?;
    let exe_str = current_exe.to_str().ok_or_else(|| "Invalid UTF-8 in executable path".to_string())?;
    let value_data = format!("\"{}\" --minimized", exe_str);

    unsafe {
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY_CURRENT_USER,
            KEY_ALL_ACCESS, REG_SZ,
        };

        let subkey = windows_sys::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let val_name = windows_sys::w!("MemClean");
        let mut hkey = std::ptr::null_mut();

        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, 0, KEY_ALL_ACCESS, &mut hkey) != 0 || hkey.is_null() {
            return Err("Failed to open HKCU Run registry key".to_string());
        }

        let res = if enable {
            let wide_data: Vec<u16> = value_data.encode_utf16().chain(std::iter::once(0)).collect();
            let r = RegSetValueExW(
                hkey,
                val_name,
                0,
                REG_SZ,
                wide_data.as_ptr() as _,
                (wide_data.len() * 2) as u32,
            );
            if r == 0 {
                Ok(())
            } else {
                Err(format!("RegSetValueExW failed with code {}", r))
            }
        } else {
            let r = RegDeleteValueW(hkey, val_name);
            if r == 0 || r == 2 {
                Ok(())
            } else {
                Err(format!("RegDeleteValueW failed with code {}", r))
            }
        };

        RegCloseKey(hkey);
        res
    }
}

#[cfg(not(windows))]
pub fn register_autostart(_enable: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_enumerate_processes_runs_without_panic() {
        let procs = enumerate_processes();
        assert!(procs.is_ok());
    }

    #[test]
    #[cfg(windows)]
    fn test_register_autostart_toggle() {
        let res = register_autostart(false);
        assert!(res.is_ok(), "Disabling autostart should succeed: {:?}", res);
    }
}
