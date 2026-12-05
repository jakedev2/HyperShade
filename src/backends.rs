//! Backends: every folder inside `Backends` is one option in the launcher's dropdown.
//! A folder is launched through its `backend.json` if it has one, otherwise its .exe is run.
use crate::settings::{data_dir, Settings};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Backend {
    pub name: String,
    pub exe: PathBuf,
    pub args: Option<String>,
    pub work_dir: PathBuf,
    pub delay_secs: Option<u64>,
    pub wait_for_roblox: bool,
    /// Programs to start if they aren't running a while after the backend started.
    pub ensure_running: Vec<EnsureRunning>,
    /// false = the backend runs its own ReShade setup: HyperShade never touches its ReShade files.
    pub manage_reshade: bool,
    /// Start the backend (and its start_after/ensure_running programs) as administrator.
    pub run_as_admin: bool,
}

#[derive(Clone, Debug)]
pub struct EnsureRunning {
    pub exe: PathBuf,
    pub after_secs: u64,
    /// true = start it even if it is already running ("start_after")
    pub always: bool,
}

#[derive(Deserialize)]
struct EnsureRunningConfig {
    exe: String,
    #[serde(default = "default_after")]
    after_secs: u64,
}

fn default_after() -> u64 {
    10
}

/// Optional `backend.json` inside a backend folder. Every field is optional.
#[derive(Deserialize, Default)]
#[serde(default)]
struct BackendConfig {
    /// Name shown in the dropdown (default: the folder name)
    name: Option<String>,
    /// Program to run, relative to the folder or absolute (default: the .exe in the folder)
    exe: Option<String>,
    /// Command line arguments
    args: Option<String>,
    /// Working directory, relative to the folder or absolute (default: the program's folder)
    working_dir: Option<String>,
    /// Seconds to wait after Roblox is detected (default: 2)
    delay_secs: Option<u64>,
    /// Wait for Roblox to be running before starting (default: true)
    wait_for_roblox: Option<bool>,
    /// e.g. [{ "exe": "overlay.exe", "after_secs": 10 }]: after the backend starts, wait, then
    /// start each program that isn't running yet (some tools fail to open their own helper).
    ensure_running: Vec<EnsureRunningConfig>,
    /// e.g. [{ "exe": "overlay.exe", "after_secs": 10 }]: always start these, a while after the backend.
    start_after: Vec<EnsureRunningConfig>,
    /// false: never install, update or restyle ReShade for this backend (default: true)
    manage_reshade: Option<bool>,
    /// true: start the program as administrator (Windows asks first). Default: false
    run_as_admin: Option<bool>,
}

/// Folders searched for backends: the app data folder and the folder next to the exe.
pub fn roots() -> Vec<PathBuf> {
    let mut v = vec![data_dir().join("Backends")];
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("Backends"))) {
        v.push(d);
    }
    v
}

fn resolve(base: &Path, p: &str) -> PathBuf {
    let path = Path::new(p);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn auto_exe(dir: &Path, folder: &str) -> Option<PathBuf> {
    let mut exes: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().map(|x| x.eq_ignore_ascii_case("exe")).unwrap_or(false))
        .collect();
    exes.sort();
    exes.iter()
        .find(|p| p.file_stem().map(|s| s.to_string_lossy().eq_ignore_ascii_case(folder)).unwrap_or(false))
        .cloned()
        .or_else(|| exes.into_iter().next())
}

fn load(dir: &Path) -> Option<Backend> {
    let folder = dir.file_name()?.to_string_lossy().into_owned();
    // "backend.json.json" happens when Windows hides the extension while renaming: accept it too.
    let cfg: BackendConfig = std::fs::read_to_string(dir.join("backend.json"))
        .or_else(|_| std::fs::read_to_string(dir.join("backend.json.json")))
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();
    let exe = match &cfg.exe {
        Some(e) => resolve(dir, e),
        None => auto_exe(dir, &folder)?,
    };
    if !exe.is_file() {
        return None;
    }
    // never offer to launch HyperShade itself
    if let (Some(me), Ok(other)) = (std::env::current_exe().ok().and_then(|m| std::fs::canonicalize(m).ok()), std::fs::canonicalize(&exe)) {
        if me == other {
            return None;
        }
    }
    let work_dir = cfg
        .working_dir
        .as_deref()
        .map(|w| resolve(dir, w))
        .unwrap_or_else(|| exe.parent().unwrap_or(dir).to_path_buf());
    Some(Backend {
        name: cfg.name.filter(|n| !n.trim().is_empty()).unwrap_or(folder),
        exe,
        args: cfg.args.filter(|a| !a.trim().is_empty()),
        work_dir,
        delay_secs: cfg.delay_secs,
        wait_for_roblox: cfg.wait_for_roblox.unwrap_or(true),
        manage_reshade: cfg.manage_reshade.unwrap_or(true),
        run_as_admin: cfg.run_as_admin.unwrap_or(false),
        ensure_running: cfg
            .ensure_running
            .iter()
            .map(|e| EnsureRunning { exe: resolve(dir, &e.exe), after_secs: e.after_secs, always: false })
            .chain(
                cfg.start_after
                    .iter()
                    .map(|e| EnsureRunning { exe: resolve(dir, &e.exe), after_secs: e.after_secs, always: true }),
            )
            .collect(),
    })
}

/// All backends found, sorted by name. A folder without a usable program is skipped.
pub fn scan() -> Vec<Backend> {
    let mut out: Vec<Backend> = Vec::new();
    for root in roots() {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        for d in dirs {
            if let Some(b) = load(&d) {
                if !out.iter().any(|o| o.name.eq_ignore_ascii_case(&b.name)) {
                    out.push(b);
                }
            }
        }
    }
    out.sort_by_key(|b| b.name.to_lowercase());
    out
}

/// Used when nothing valid is selected: a LunarShade build if present, otherwise the first one.
fn default_pick(all: &[Backend]) -> Option<Backend> {
    all.iter()
        .find(|b| b.name.to_lowercase().starts_with("lunarshade"))
        .or_else(|| all.first())
        .cloned()
}

/// The backend chosen in the launcher, or the default if that one is gone.
pub fn pick(all: &[Backend], s: &Settings) -> Option<Backend> {
    match &s.backend {
        Some(n) => all.iter().find(|b| b.name.eq_ignore_ascii_case(n)).cloned().or_else(|| default_pick(all)),
        None => default_pick(all),
    }
}

/// True if a backend whose program lives in `dir` said "manage_reshade": false.
pub fn reshade_unmanaged(dir: &Path) -> bool {
    scan().iter().any(|b| !b.manage_reshade && b.exe.parent().is_some_and(|p| p == dir))
}

pub fn selected(s: &Settings) -> Option<Backend> {
    pick(&scan(), s)
}
