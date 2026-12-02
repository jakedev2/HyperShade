//! Keeps ReShade up to date from reshade.me.
//! The newest version is read from the download link on reshade.me, its official setup is
//! downloaded, its signature checked, and `ReShade64.dll` is taken out of it (the setup holds a
//! zip). That DLL is cached in `%LOCALAPPDATA%\HyperShade\ReShade\<version>\dxgi.dll` and copied
//! over the `dxgi.dll` of every backend folder that has ReShade installed.
use crate::settings::data_dir;
use crate::sys;
use std::path::{Path, PathBuf};

/// The ReShade version bundled into HyperShade.exe.
pub const BUNDLED: &str = "6.8.0";
const HOME: &str = "https://reshade.me/";

fn cache_root() -> PathBuf {
    data_dir().join("ReShade")
}

/// Newest ReShade HyperShade has (downloaded or bundled).
pub fn current_version() -> String {
    std::fs::read_to_string(cache_root().join("version.txt"))
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| crate::updater::is_newer(v, BUNDLED) && latest_dll_for(v).is_some())
        .unwrap_or_else(|| BUNDLED.to_string())
}

fn latest_dll_for(version: &str) -> Option<PathBuf> {
    let p = cache_root().join(version).join("dxgi.dll");
    p.is_file().then_some(p)
}

/// The downloaded DLL, when it is newer than the bundled one.
pub fn latest_dll() -> Option<PathBuf> {
    let v = current_version();
    if v == BUNDLED {
        None
    } else {
        latest_dll_for(&v)
    }
}

pub fn setup_url(version: &str) -> String {
    format!("{HOME}downloads/ReShade_Setup_{version}.exe")
}

/// Latest version from the "ReShade_Setup_X.Y.Z.exe" link on reshade.me (not the Addon build).
fn latest_online() -> Result<String, String> {
    let html = sys::http_get_text(HOME)?;
    let mut best: Option<String> = None;
    let key = "ReShade_Setup_";
    let mut rest = html.as_str();
    while let Some(i) = rest.find(key) {
        rest = &rest[i + key.len()..];
        let v: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let v = v.trim_end_matches('.').to_string();
        if rest[v.len()..].starts_with(".exe") && v.contains('.') {
            if best.as_deref().map(|b| crate::updater::is_newer(&v, b)).unwrap_or(true) {
                best = Some(v);
            }
        }
    }
    best.ok_or_else(|| "no download link found on reshade.me".to_string())
}

/// ReShade signs its setup with its own certificate (CN=ReShade, valid to 2039). Windows doesn't
/// trust that root, so instead of "Valid" we require an intact signature from exactly this cert.
const RESHADE_CERT_THUMBPRINT: &str = "589690208A5E52FB96980C4A6698F50ACD47C49F";

/// True if the file is unmodified and signed with ReShade's certificate.
fn signed_by_reshade(file: &Path) -> bool {
    // UnknownError = intact signature, untrusted root (expected); HashMismatch/NotSigned = rejected.
    let script = format!(
        "$s = Get-AuthenticodeSignature -LiteralPath '{}'; if (($s.Status -eq 'Valid' -or $s.Status -eq 'UnknownError') -and $s.SignerCertificate.Thumbprint -eq '{}') {{ 'ok' }}",
        file.display().to_string().replace('\'', "''"),
        RESHADE_CERT_THUMBPRINT
    );
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.output().map(|o| String::from_utf8_lossy(&o.stdout).trim() == "ok").unwrap_or(false)
}

/// Downloads a newer ReShade if there is one. Returns the new version.
pub fn check() -> Result<Option<String>, String> {
    let online = latest_online()?;
    let have = current_version();
    if !crate::updater::is_newer(&online, &have) {
        return Ok(None);
    }
    let work = data_dir().join("Updates").join(format!("reshade-{online}"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = (|| {
        let setup = work.join(format!("ReShade_Setup_{online}.exe"));
        sys::download(&setup_url(&online), &setup)?;
        if !signed_by_reshade(&setup) {
            return Err("the downloaded ReShade setup isn't signed by ReShade, so it was discarded".to_string());
        }
        sys::extract_zip_entry(&setup, "ReShade64.dll", &work)?;
        let dll = work.join("ReShade64.dll");
        if dll.metadata().map(|m| m.len() < 500_000).unwrap_or(true) {
            return Err("ReShade64.dll was missing from the setup".to_string());
        }
        let dest = cache_root().join(&online);
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        std::fs::copy(&dll, dest.join("dxgi.dll")).map_err(|e| e.to_string())?;
        std::fs::write(cache_root().join("version.txt"), &online).map_err(|e| e.to_string())?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result?;
    sys::log(&format!("ReShade {online} downloaded from reshade.me"));
    // keep only the newest cached version
    if let Ok(rd) = std::fs::read_dir(cache_root()) {
        for e in rd.flatten() {
            if e.path().is_dir() && e.file_name().to_string_lossy() != online {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    Ok(Some(online))
}

/// Copies the newest ReShade DLL into every backend folder that has ReShade installed
/// (a `dxgi.dll` or switched-off `dxgi.dll.off` next to a `ReShade.ini`).
/// Returns how many folders were updated; folders in use are tried again next time.
pub fn apply_to_backends() -> usize {
    let Some(new_dll) = latest_dll() else { return 0 };
    let Ok(new_bytes) = std::fs::read(&new_dll) else { return 0 };
    let mut updated = 0;
    for root in crate::backends::roots() {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let dir = e.path();
            if !dir.join("ReShade.ini").is_file() {
                continue;
            }
            for name in ["dxgi.dll", "dxgi.dll.off"] {
                let target = dir.join(name);
                if !target.is_file() {
                    continue;
                }
                if std::fs::read(&target).map(|b| b == new_bytes).unwrap_or(true) {
                    continue; // already current
                }
                // write next to it, then swap: a DLL in use can't be replaced
                let tmp = dir.join(format!("{name}.new"));
                if std::fs::write(&tmp, &new_bytes).is_ok() && std::fs::rename(&tmp, &target).is_ok() {
                    updated += 1;
                    sys::log(&format!("ReShade updated in {}", dir.display()));
                } else {
                    let _ = std::fs::remove_file(&tmp);
                }
            }
        }
    }
    updated
}
