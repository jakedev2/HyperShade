//! Thin OS layer: shell launch, memory sample, local time, download, activity log.
use std::path::Path;

pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub dow: u32, // 0 = Sunday
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
}

// ------------------------------------------------------------------ Windows
#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    /// ShellExecute "open": works for URLs, protocol links (roblox-player:) and .exe files,
    /// and shows the normal UAC prompt if the target asks for administrator rights.
    pub fn shell_open(target: &str, params: Option<&str>, dir: Option<&Path>) -> Result<(), String> {
        shell_open_as(target, params, dir, false)
    }

    /// Like `shell_open`; with `admin`, Windows asks (UAC) to run it as administrator.
    pub fn shell_open_as(target: &str, params: Option<&str>, dir: Option<&Path>, admin: bool) -> Result<(), String> {
        let file = wide(std::ffi::OsStr::new(target));
        let verb = wide(std::ffi::OsStr::new(if admin { "runas" } else { "open" }));
        let dirw = dir.map(|d| wide(d.as_os_str()));
        let paramw = params.map(|p| wide(std::ffi::OsStr::new(p)));
        let ret = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                paramw.as_ref().map(|p| p.as_ptr()).unwrap_or(std::ptr::null()),
                dirw.as_ref().map(|d| d.as_ptr()).unwrap_or(std::ptr::null()),
                SW_SHOWNORMAL,
            )
        };
        if (ret as usize) > 32 {
            Ok(())
        } else {
            Err(format!("Windows could not open it (code {})", ret as usize))
        }
    }

    /// True once the Roblox game window itself is on screen. The updater/splash runs under the
    /// same exe name, so the process alone is not enough: look for a visible "WINDOWSCLIENT"
    /// window owned by RobloxPlayerBeta.exe.
    pub fn is_roblox_window_open() -> bool {
        use windows_sys::core::BOOL;
        use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetClassNameW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        };

        unsafe extern "system" fn check(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                if IsWindowVisible(hwnd) == 0 {
                    return 1;
                }
                let mut class = [0u16; 64];
                let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
                if n <= 0 || String::from_utf16_lossy(&class[..n as usize]) != "WINDOWSCLIENT" {
                    return 1;
                }
                // a real game window has a real size (or is minimised)
                let mut r: RECT = std::mem::zeroed();
                GetWindowRect(hwnd, &mut r);
                if IsIconic(hwnd) == 0 && (r.right - r.left < 200 || r.bottom - r.top < 150) {
                    return 1;
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if h.is_null() {
                    return 1;
                }
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
                CloseHandle(h);
                if ok != 0 && String::from_utf16_lossy(&buf[..len as usize]).to_lowercase().ends_with("robloxplayerbeta.exe") {
                    *(lparam as *mut bool) = true;
                    return 0; // stop
                }
                1
            }
        }

        let mut found = false;
        unsafe {
            EnumWindows(Some(check), &mut found as *mut bool as LPARAM);
        }
        found
    }

    /// True if a process with this exe name is running.
    pub fn is_process_running(name: &str) -> bool {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
        };
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return false;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut found = false;
            let mut ok = Process32FirstW(snap, &mut entry);
            while ok != 0 {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(name) {
                    found = true;
                    break;
                }
                ok = Process32NextW(snap, &mut entry);
            }
            CloseHandle(snap);
            found
        }
    }

    /// Native Windows open-file dialog (IFileDialog) - no GUI toolkit needed.
    pub fn pick_file(title: &str, filter_name: &str) -> Option<std::path::PathBuf> {
        rfd::FileDialog::new().set_title(title).add_filter(filter_name, &["exe"]).pick_file()
    }

    pub fn pick_zip_in(title: &str, start_dir: Option<&Path>) -> Option<std::path::PathBuf> {
        let mut d = rfd::FileDialog::new().set_title(title).add_filter("Zip files (*.zip)", &["zip"]);
        if let Some(dir) = start_dir {
            d = d.set_directory(dir);
        }
        d.pick_file()
    }

    pub fn working_set_bytes() -> Option<u64> {
        unsafe {
            let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) != 0 {
                Some(pmc.WorkingSetSize as u64)
            } else {
                None
            }
        }
    }

    pub fn local_time() -> LocalTime {
        unsafe {
            let mut st: SYSTEMTIME = std::mem::zeroed();
            GetLocalTime(&mut st);
            LocalTime {
                year: st.wYear as i32,
                month: st.wMonth as u32,
                day: st.wDay as u32,
                dow: st.wDayOfWeek as u32,
                hour: st.wHour as u32,
                min: st.wMinute as u32,
                sec: st.wSecond as u32,
            }
        }
    }

    /// Uses curl.exe (ships with Windows 10 1803+ / 11) so we don't carry an HTTP+TLS stack in the exe.
    pub fn download(url: &str, dest: &Path) -> Result<(), String> {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let curl = std::process::Command::new("curl.exe")
            .args(["-L", "--fail", "--silent", "--show-error", "--max-time", "900", "-o"])
            .arg(dest)
            .arg(url)
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        match curl {
            Ok(out) if out.status.success() => Ok(()),
            Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
            Err(_) => {
                // Fallback: PowerShell
                let script = format!(
                    "$ProgressPreference='SilentlyContinue'; Invoke-WebRequest -UseBasicParsing -Uri '{}' -OutFile '{}'",
                    url,
                    dest.display()
                );
                let out = std::process::Command::new("powershell.exe")
                    .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .map_err(|e| e.to_string())?;
                if out.status.success() {
                    Ok(())
                } else {
                    Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
                }
            }
        }
    }

}

// ------------------------------------------------------------ non-Windows (dev only)
#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn shell_open(_target: &str, _params: Option<&str>, _dir: Option<&Path>) -> Result<(), String> {
        Err("shell launch is only available on Windows".into())
    }

    pub fn shell_open_as(_target: &str, _params: Option<&str>, _dir: Option<&Path>, _admin: bool) -> Result<(), String> {
        Err("shell launch is only available on Windows".into())
    }

    pub fn pick_file(_title: &str, _filter_name: &str) -> Option<std::path::PathBuf> {
        None
    }

    pub fn pick_zip_in(_title: &str, _start_dir: Option<&Path>) -> Option<std::path::PathBuf> {
        None
    }

    pub fn is_process_running(_name: &str) -> bool {
        false
    }

    pub fn is_roblox_window_open() -> bool {
        false
    }

    pub fn working_set_bytes() -> Option<u64> {
        let s = std::fs::read_to_string("/proc/self/statm").ok()?;
        let pages: u64 = s.split_whitespace().nth(1)?.parse().ok()?;
        Some(pages * 4096)
    }

    pub fn local_time() -> LocalTime {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        LocalTime {
            year: (y + if m <= 2 { 1 } else { 0 }) as i32,
            month: m as u32,
            day: d as u32,
            dow: ((days + 4).rem_euclid(7)) as u32,
            hour: (rem / 3600) as u32,
            min: ((rem % 3600) / 60) as u32,
            sec: (rem % 60) as u32,
        }
    }

    pub fn download(url: &str, dest: &Path) -> Result<(), String> {
        let out = std::process::Command::new("curl")
            .args(["-L", "--fail", "--silent", "--show-error", "-o"])
            .arg(dest)
            .arg(url)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }

}

/// GET a URL and return the body as text (curl ships with Windows 10/11).
pub fn http_get_text(url: &str) -> Result<String, String> {
    let mut cmd = std::process::Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    cmd.args(["-L", "--fail", "--silent", "--show-error", "--max-time", "30"])
        .args(["-H", "Accept: application/vnd.github+json", "-A", "HyperShade-Updater"])
        .arg(url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub use imp::{download, is_process_running, is_roblox_window_open, local_time, pick_file, pick_zip_in, shell_open, shell_open_as, working_set_bytes};

pub fn log(msg: &str) {
    use std::io::Write;
    let t = local_time();
    let dir = crate::settings::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("activity.log")) {
        let _ = writeln!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}  {}",
            t.year, t.month, t.day, t.hour, t.min, t.sec, msg
        );
    }
}

#[cfg(windows)]
pub fn extract_zip(zip: &Path, dest: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // tar.exe ships with Windows 10/11 and reads zip files
    let tar = std::process::Command::new("tar.exe")
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(dest)
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    if let Ok(out) = &tar {
        if out.status.success() {
            return Ok(());
        }
    }
    let script = format!(
        "$ProgressPreference='SilentlyContinue'; Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        zip.display(),
        dest.display()
    );
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Extracts one file from a zip (or an exe with a zip inside, like ReShade's setup) into `dest`.
#[cfg(windows)]
pub fn extract_zip_entry(zip: &Path, entry: &str, dest: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("tar.exe")
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(dest)
        .arg(entry)
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(not(windows))]
pub fn extract_zip_entry(_zip: &Path, _entry: &str, _dest: &Path) -> Result<(), String> {
    Err("extracting archives is only available on Windows".into())
}

#[cfg(not(windows))]
pub fn extract_zip(_zip: &Path, _dest: &Path) -> Result<(), String> {
    Err("extracting archives is only available on Windows".into())
}

#[cfg(windows)]
pub fn pick_zip(title: &str) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().set_title(title).add_filter("ReShade library (*.zip)", &["zip"]).pick_file()
}

#[cfg(not(windows))]
pub fn pick_zip(_title: &str) -> Option<std::path::PathBuf> {
    None
}
