use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Same file + field names as the old C# build, so existing settings keep working.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    #[serde(rename = "ReShadeSetupPath")]
    pub reshade_setup_path: Option<String>,
    #[serde(rename = "RobloxExePath")]
    pub roblox_exe_path: Option<String>,
    #[serde(rename = "ReShadeTargetExePath")]
    pub reshade_target_exe_path: Option<String>,
    #[serde(rename = "HyperShadeExePath")]
    pub hypershade_exe_path: Option<String>,
    #[serde(rename = "LaunchHyperShadeWithRoblox")]
    pub auto_launch: bool,
    #[serde(rename = "LaunchDelaySeconds")]
    pub launch_delay_secs: u32,
    #[serde(rename = "ThemeDark")]
    pub dark_mode: bool,
    #[serde(rename = "ThemeAccent")]
    pub accent: u32,
    #[serde(rename = "LibraryZipPath")]
    pub library_zip_path: Option<String>,
    #[serde(rename = "LeanReShade")]
    pub lean_reshade: bool,
    #[serde(rename = "ShowReShadeFps")]
    pub show_fps: bool,
    #[serde(rename = "Backend")]
    pub backend: Option<String>,
    /// ReShade menu key as [virtual-key, ctrl, shift, alt]. None = leave ReShade's own setting alone.
    #[serde(rename = "ReShadeMenuKey")]
    pub menu_key: Option<[u32; 4]>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            reshade_setup_path: None,
            roblox_exe_path: None,
            reshade_target_exe_path: None,
            hypershade_exe_path: None,
            auto_launch: true,
            launch_delay_secs: 10,
            dark_mode: true,
            accent: 0, // blue
            library_zip_path: None,
            lean_reshade: true,
            show_fps: true,
            backend: None,
            menu_key: None,
        }
    }
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("HyperShade")
}

fn legacy_settings_file() -> PathBuf {
    data_dir().with_file_name("LunarShade").join("settings.json")
}

fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read_to_string(settings_file())
            .or_else(|_| std::fs::read_to_string(legacy_settings_file()))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(settings_file(), json);
        }
    }
}

pub fn is_file(p: &Option<String>) -> bool {
    p.as_deref().map(|s| !s.trim().is_empty() && Path::new(s).is_file()).unwrap_or(false)
}

/// Newest RobloxPlayerBeta.exe under %LOCALAPPDATA%\Roblox\Versions\version-*
pub fn detect_roblox() -> Option<String> {
    let versions = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?.join("Roblox").join("Versions");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(versions).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if !name.starts_with("version-") {
            continue;
        }
        let exe = entry.path().join("RobloxPlayerBeta.exe");
        if let Ok(meta) = std::fs::metadata(&exe) {
            let when = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            if best.as_ref().map(|(t, _)| when > *t).unwrap_or(true) {
                best = Some((when, exe));
            }
        }
    }
    best.map(|(_, p)| p.to_string_lossy().into_owned())
}
