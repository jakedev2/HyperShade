//! Self-update from GitHub Releases.
//! The newest release's `HyperShade-Setup-*.exe` asset is downloaded in the background,
//! then run silently (Inno Setup) when the user accepts the prompt or closes the app.
use crate::settings::data_dir;
use crate::sys;
use std::path::PathBuf;

pub const REPO: &str = "jakedev2/HyperShade";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub asset_url: String,
    pub asset_name: String,
}

/// "v1.2.3" / "1.2.3" -> [1,2,3]
fn parse(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches(['v', 'V'])
        .split(|c: char| c == '.' || c == '-' || c == '+')
        .map_while(|p| p.parse::<u64>().ok())
        .collect()
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (a, b) = (parse(candidate), parse(current));
    if a.is_empty() {
        return false;
    }
    let n = a.len().max(b.len());
    for i in 0..n {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// The latest published release, if it is newer than this build and has an installer asset.
pub fn check() -> Result<Option<Release>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let body = sys::http_get_text(&url)?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or_default().to_string();
    if !is_newer(&tag, CURRENT) {
        return Ok(None);
    }
    let asset = v["assets"].as_array().and_then(|a| {
        a.iter().find(|x| {
            let n = x["name"].as_str().unwrap_or_default().to_lowercase();
            n.starts_with("hypershade-setup") && n.ends_with(".exe")
        })
    });
    let Some(asset) = asset else { return Ok(None) };
    Ok(Some(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        asset_url: asset["browser_download_url"].as_str().unwrap_or_default().to_string(),
        asset_name: asset["name"].as_str().unwrap_or("HyperShade-Setup.exe").to_string(),
    }))
}

fn updates_dir() -> PathBuf {
    data_dir().join("Updates")
}

/// Downloads the installer (once) and returns its path.
pub fn download(r: &Release) -> Result<PathBuf, String> {
    let dir = updates_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(&r.asset_name);
    if dest.is_file() && dest.metadata().map(|m| m.len() > 1_000_000).unwrap_or(false) {
        return Ok(dest);
    }
    let part = dir.join(format!("{}.part", r.asset_name));
    let _ = std::fs::remove_file(&part);
    sys::download(&r.asset_url, &part)?;
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

/// Removes installers left over from earlier updates.
pub fn clean_old() {
    let Ok(rd) = std::fs::read_dir(updates_dir()) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_lowercase();
        let keep = parse(name.trim_start_matches("hypershade-setup-").trim_end_matches(".exe"));
        let ver = keep.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(".");
        if ver.is_empty() || !is_newer(&ver, CURRENT) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Runs the installer silently. With `relaunch`, the installer starts HyperShade again when done.
pub fn run_installer(path: &std::path::Path, relaunch: bool) -> Result<(), String> {
    let mut args = String::from("/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS");
    if relaunch {
        args.push_str(" /AUTOUPDATE=1");
    }
    sys::log(&format!("Installing update: {}", path.display()));
    sys::shell_open(&path.to_string_lossy(), Some(&args), path.parent())
}
