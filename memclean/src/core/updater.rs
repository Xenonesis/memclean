use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

type InternetOpenAFn = unsafe extern "system" fn(
    *const u8,
    u32,
    *const u8,
    *const u8,
    u32,
) -> *mut c_void;

type InternetCloseHandleFn = unsafe extern "system" fn(*mut c_void) -> i32;

type InternetOpenUrlAFn = unsafe extern "system" fn(
    *mut c_void,
    *const u8,
    *const u8,
    u32,
    u32,
    usize,
) -> *mut c_void;

type InternetReadFileFn = unsafe extern "system" fn(
    *mut c_void,
    *mut u8,
    u32,
    *mut u32,
) -> i32;

type InternetSetOptionAFn = unsafe extern "system" fn(
    *mut c_void,
    u32,
    *const c_void,
    u32,
) -> i32;

const INTERNET_OPEN_TYPE_DIRECT: u32 = 1;
const INTERNET_FLAG_RELOAD: u32 = 0x80000000;
const INTERNET_FLAG_SECURE: u32 = 0x00800000;
const INTERNET_OPTION_CONNECT_TIMEOUT: u32 = 2;
const INTERNET_OPTION_RECEIVE_TIMEOUT: u32 = 6;

const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/Xenonesis/memclean/releases/latest";
const MIN_PE_SIZE_BYTES: usize = 64 * 1024;

/// Silent Inno Setup arguments used for one-click installed updates.
/// `/RELAUNCH=1` triggers the silent post-install relaunch rule in `installer/setup.iss`.
pub const SILENT_INSTALLER_ARGS: &str =
    "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /SP- /RELAUNCH=1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMode {
    Installed,
    Portable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// Portable binary was swapped in-place; caller should launch `exe_path` and exit.
    PortableReplaced { exe_path: PathBuf },
    /// Silent installer was downloaded; caller should launch `installer_path` with
    /// `SILENT_INSTALLER_ARGS` and exit.
    SilentInstallerReady { installer_path: PathBuf },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub html_url: String,
    pub setup_download_url: Option<String>,
    pub portable_download_url: Option<String>,
    pub release_notes: String,
}

#[derive(Deserialize)]
struct GithubAsset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
}

#[derive(Deserialize)]
struct GithubReleasePayload {
    tag_name: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

struct WinINet {
    open: InternetOpenAFn,
    close: InternetCloseHandleFn,
    open_url: InternetOpenUrlAFn,
    read_file: InternetReadFileFn,
    set_option: InternetSetOptionAFn,
}

static WININET_API: OnceLock<Result<WinINet, &'static str>> = OnceLock::new();

impl WinINet {
    fn get() -> Result<&'static Self, String> {
        WININET_API
            .get_or_init(|| unsafe {
                let h_mod = LoadLibraryA(b"wininet.dll\0".as_ptr());
                if h_mod.is_null() {
                    return Err("Failed to load wininet.dll");
                }

                let p_open = GetProcAddress(h_mod, b"InternetOpenA\0".as_ptr())
                    .ok_or("Failed to resolve InternetOpenA")?;
                let p_close = GetProcAddress(h_mod, b"InternetCloseHandle\0".as_ptr())
                    .ok_or("Failed to resolve InternetCloseHandle")?;
                let p_open_url = GetProcAddress(h_mod, b"InternetOpenUrlA\0".as_ptr())
                    .ok_or("Failed to resolve InternetOpenUrlA")?;
                let p_read_file = GetProcAddress(h_mod, b"InternetReadFile\0".as_ptr())
                    .ok_or("Failed to resolve InternetReadFile")?;
                let p_set_option = GetProcAddress(h_mod, b"InternetSetOptionA\0".as_ptr())
                    .ok_or("Failed to resolve InternetSetOptionA")?;

                Ok(Self {
                    open: std::mem::transmute(p_open),
                    close: std::mem::transmute(p_close),
                    open_url: std::mem::transmute(p_open_url),
                    read_file: std::mem::transmute(p_read_file),
                    set_option: std::mem::transmute(p_set_option),
                })
            })
            .as_ref()
            .map_err(|e| (*e).to_string())
    }
}

pub fn parse_semver(tag: &str) -> (u32, u32, u32) {
    let clean = tag.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split('.');
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (major, minor, patch)
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    parse_semver(latest) > parse_semver(current)
}

pub fn parse_github_release_json(json_str: &str) -> Result<ReleaseInfo, String> {
    let payload: GithubReleasePayload =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid JSON: {}", e))?;

    let tag_name = payload.tag_name.ok_or("Missing tag_name")?;
    let mut setup_download_url = None;
    let mut portable_download_url = None;

    for asset in payload.assets {
        if asset.name.eq_ignore_ascii_case("MemClean_Setup.exe") {
            setup_download_url = Some(asset.browser_download_url);
        } else if asset.name.eq_ignore_ascii_case("memclean.exe") {
            portable_download_url = Some(asset.browser_download_url);
        }
    }

    Ok(ReleaseInfo {
        tag_name,
        html_url: payload.html_url,
        setup_download_url,
        portable_download_url,
        release_notes: payload.body.unwrap_or_default(),
    })
}

fn http_get_with_timeout(url: &str, timeout_ms: u32) -> Result<Vec<u8>, String> {
    let inet = WinINet::get()?;
    let user_agent = b"MemClean-App\0";
    let h_internet = unsafe {
        (inet.open)(
            user_agent.as_ptr(),
            INTERNET_OPEN_TYPE_DIRECT,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if h_internet.is_null() {
        return Err("InternetOpenA failed".to_string());
    }

    unsafe {
        (inet.set_option)(
            h_internet,
            INTERNET_OPTION_CONNECT_TIMEOUT,
            &timeout_ms as *const _ as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        (inet.set_option)(
            h_internet,
            INTERNET_OPTION_RECEIVE_TIMEOUT,
            &timeout_ms as *const _ as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }

    let url_c = std::ffi::CString::new(url).map_err(|_| "Invalid URL string")?;
    let headers = b"Accept: application/vnd.github.v3+json\r\nUser-Agent: MemClean-App\r\n\0";

    let h_url = unsafe {
        (inet.open_url)(
            h_internet,
            url_c.as_ptr() as *const u8,
            headers.as_ptr(),
            headers.len() as u32 - 1,
            INTERNET_FLAG_RELOAD | INTERNET_FLAG_SECURE,
            0,
        )
    };

    if h_url.is_null() {
        unsafe { (inet.close)(h_internet) };
        return Err("InternetOpenUrlA failed".to_string());
    }

    let mut body = Vec::with_capacity(8192);
    let mut buffer = [0u8; 8192];
    let mut bytes_read = 0u32;

    loop {
        let res = unsafe {
            (inet.read_file)(
                h_url,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut bytes_read as *mut u32,
            )
        };
        if res == 0 || bytes_read == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..bytes_read as usize]);
    }

    unsafe {
        (inet.close)(h_url);
        (inet.close)(h_internet);
    }

    Ok(body)
}

pub fn check_for_update() -> Result<Option<ReleaseInfo>, String> {
    let bytes = http_get_with_timeout(GITHUB_LATEST_RELEASE_URL, 5_000)?;
    let json_str = String::from_utf8(bytes).map_err(|e| format!("UTF8 error: {}", e))?;
    let info = parse_github_release_json(&json_str)?;

    let current_version = env!("CARGO_PKG_VERSION");
    if is_newer_version(current_version, &info.tag_name) {
        Ok(Some(info))
    } else {
        Ok(None)
    }
}

pub fn validate_pe_binary(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < MIN_PE_SIZE_BYTES {
        return Err(format!(
            "Downloaded binary too small ({} bytes)",
            bytes.len()
        ));
    }
    if !bytes.starts_with(b"MZ") {
        return Err("Downloaded file is not a valid Windows executable".to_string());
    }
    Ok(())
}

pub fn download_file(url: &str, dest_path: &Path) -> Result<(), String> {
    let bytes = http_get_with_timeout(url, 30_000)?;
    let mut file = File::create(dest_path)
        .map_err(|e| format!("Failed to create destination file: {}", e))?;
    file.write_all(&bytes)
        .map_err(|e| format!("Failed to write downloaded bytes: {}", e))?;
    file.flush()
        .map_err(|e| format!("Failed to flush file: {}", e))?;
    Ok(())
}

pub fn download_verified_exe(url: &str, dest_path: &Path) -> Result<(), String> {
    let bytes = http_get_with_timeout(url, 30_000)?;
    validate_pe_binary(&bytes)?;
    let mut file = File::create(dest_path)
        .map_err(|e| format!("Failed to create destination file: {}", e))?;
    file.write_all(&bytes)
        .map_err(|e| format!("Failed to write downloaded bytes: {}", e))?;
    file.flush()
        .map_err(|e| format!("Failed to flush file: {}", e))?;
    Ok(())
}

/// Detects whether `exe_path` belongs to an Inno Setup installation or is a portable binary.
pub fn detect_install_mode(exe_path: &Path) -> InstallMode {
    if let Some(dir) = exe_path.parent() {
        if dir.join("unins000.exe").exists() {
            return InstallMode::Installed;
        }
    }
    let lower = exe_path.to_string_lossy().to_ascii_lowercase();
    if lower.contains("\\program files\\") || lower.contains("\\program files (x86)\\") {
        return InstallMode::Installed;
    }
    InstallMode::Portable
}

pub fn current_install_mode() -> InstallMode {
    std::env::current_exe()
        .map(|p| detect_install_mode(&p))
        .unwrap_or(InstallMode::Installed)
}

fn backup_path_for(exe_path: &Path) -> PathBuf {
    let mut os = exe_path.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

fn staged_path_for(exe_path: &Path) -> PathBuf {
    let mut os = exe_path.as_os_str().to_os_string();
    os.push(".new");
    PathBuf::from(os)
}

/// Atomically replaces `current_exe` with `staged_new` using Windows' allowed
/// rename-of-running-executable behavior, rolling back if the final rename fails.
pub fn apply_portable_self_update(current_exe: &Path, staged_new: &Path) -> Result<(), String> {
    let backup = backup_path_for(current_exe);
    if backup.exists() {
        let _ = fs::remove_file(&backup);
    }

    fs::rename(current_exe, &backup)
        .map_err(|e| format!("Failed to move current binary aside: {}", e))?;

    if let Err(e) = fs::rename(staged_new, current_exe) {
        // Best-effort rollback so the user is never left without a binary.
        let _ = fs::rename(&backup, current_exe);
        return Err(format!("Failed to promote updated binary: {}", e));
    }

    Ok(())
}

/// Removes leftover `.old` / `.new` update staging files next to `exe_path`.
pub fn cleanup_stale_update_files_at(exe_path: &Path) {
    let backup = backup_path_for(exe_path);
    if backup.exists() {
        let _ = fs::remove_file(&backup);
    }
    let staged = staged_path_for(exe_path);
    if staged.exists() {
        let _ = fs::remove_file(&staged);
    }
}

/// Called once on startup to clean up artifacts left by a prior portable self-update.
pub fn cleanup_stale_update_files() {
    if let Ok(exe) = std::env::current_exe() {
        cleanup_stale_update_files_at(&exe);
    }
}

/// Performs a one-click update:
/// - **Portable mode**: downloads `memclean.exe` next to the current binary, validates it,
///   and atomically swaps it in-place (falling back to the silent installer if the folder is read-only).
/// - **Installed mode**: downloads `MemClean_Setup.exe` to `%TEMP%` and validates it so the caller
///   can launch it with `SILENT_INSTALLER_ARGS`.
pub fn perform_one_click_update(release: &ReleaseInfo) -> Result<UpdateOutcome, String> {
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Failed to locate current executable: {}", e))?;
    let mode = detect_install_mode(&current_exe);

    if mode == InstallMode::Portable {
        if let Some(portable_url) = release.portable_download_url.as_deref() {
            let staged = staged_path_for(&current_exe);
            match download_verified_exe(portable_url, &staged) {
                Ok(()) => match apply_portable_self_update(&current_exe, &staged) {
                    Ok(()) => {
                        return Ok(UpdateOutcome::PortableReplaced {
                            exe_path: current_exe,
                        });
                    }
                    Err(_) => {
                        let _ = fs::remove_file(&staged);
                        // Fall through to silent installer fallback if in-place swap failed
                    }
                },
                Err(_) => {
                    let _ = fs::remove_file(&staged);
                    // Fall through to silent installer fallback if directory isn't writable
                }
            }
        }
    }

    let setup_url = release
        .setup_download_url
        .as_deref()
        .ok_or_else(|| "Release does not contain MemClean_Setup.exe".to_string())?;
    let temp_installer = std::env::temp_dir().join("MemClean_Setup.exe");
    download_verified_exe(setup_url, &temp_installer)?;
    Ok(UpdateOutcome::SilentInstallerReady {
        installer_path: temp_installer,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_parsing() {
        assert_eq!(parse_semver("v1.0.0"), (1, 0, 0));
        assert_eq!(parse_semver("1.2.3"), (1, 2, 3));
        assert_eq!(parse_semver("V2.10.4"), (2, 10, 4));
        assert_eq!(parse_semver("v0.5"), (0, 5, 0));
        assert_eq!(parse_semver("invalid"), (0, 0, 0));
    }

    #[test]
    fn test_version_comparison() {
        assert!(is_newer_version("1.0.0", "v1.0.1"));
        assert!(is_newer_version("1.0.0", "1.1.0"));
        assert!(is_newer_version("1.0.0", "v2.0.0"));
        assert!(!is_newer_version("1.0.0", "v1.0.0"));
        assert!(!is_newer_version("1.1.0", "v1.0.5"));
        assert!(!is_newer_version("2.0.0", "v1.9.9"));
    }

    #[test]
    fn test_parse_github_release_json() {
        let json = r#"{
            "tag_name": "v1.1.0",
            "html_url": "https://github.com/Xenonesis/memclean/releases/tag/v1.1.0",
            "body": "New scheduler timer and ISLC features.",
            "assets": [
                {
                    "name": "MemClean_Setup.exe",
                    "browser_download_url": "https://github.com/download/MemClean_Setup.exe"
                },
                {
                    "name": "memclean.exe",
                    "browser_download_url": "https://github.com/download/memclean.exe"
                }
            ]
        }"#;

        let res = parse_github_release_json(json).unwrap();
        assert_eq!(res.tag_name, "v1.1.0");
        assert_eq!(
            res.html_url,
            "https://github.com/Xenonesis/memclean/releases/tag/v1.1.0"
        );
        assert_eq!(
            res.setup_download_url.as_deref(),
            Some("https://github.com/download/MemClean_Setup.exe")
        );
        assert_eq!(
            res.portable_download_url.as_deref(),
            Some("https://github.com/download/memclean.exe")
        );
        assert_eq!(res.release_notes, "New scheduler timer and ISLC features.");
    }

    #[test]
    fn test_validate_pe_binary() {
        let mut valid = vec![0u8; MIN_PE_SIZE_BYTES];
        valid[0] = b'M';
        valid[1] = b'Z';
        assert!(validate_pe_binary(&valid).is_ok());

        let too_small = b"MZshort";
        assert!(validate_pe_binary(too_small).is_err());

        let html_error = vec![b'<'; MIN_PE_SIZE_BYTES];
        assert!(validate_pe_binary(&html_error).is_err());
    }

    #[test]
    fn test_detect_install_mode() {
        assert_eq!(
            detect_install_mode(Path::new(r"C:\Program Files (x86)\MemClean\memclean.exe")),
            InstallMode::Installed
        );
        assert_eq!(
            detect_install_mode(Path::new(r"C:\Program Files\MemClean\memclean.exe")),
            InstallMode::Installed
        );
        assert_eq!(
            detect_install_mode(Path::new(r"D:\Tools\MemClean\memclean.exe")),
            InstallMode::Portable
        );
    }

    #[test]
    fn test_portable_self_update_swap_and_cleanup() {
        let dir = std::env::temp_dir().join(format!(
            "memclean_self_update_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let exe = dir.join("memclean.exe");
        let staged = staged_path_for(&exe);
        let backup = backup_path_for(&exe);

        fs::write(&exe, b"OLD_BINARY").unwrap();
        fs::write(&staged, b"NEW_BINARY").unwrap();

        apply_portable_self_update(&exe, &staged).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"NEW_BINARY");
        assert_eq!(fs::read(&backup).unwrap(), b"OLD_BINARY");
        assert!(!staged.exists());

        cleanup_stale_update_files_at(&exe);
        assert!(!backup.exists());
        assert!(!staged.exists());
        assert_eq!(fs::read(&exe).unwrap(), b"NEW_BINARY");

        let _ = fs::remove_dir_all(&dir);
    }
}
