#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]

mod backend_updates;
mod backends;
mod gfx;
mod reshade_bundle;
mod reshade_update;
mod settings;
mod sys;
mod theme;
mod updater;

use settings::{detect_roblox, is_file, Settings};
use slint::{ComponentHandle, SharedString, TimerMode};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

slint::include_modules!();

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Opens the installed Roblox app through its registered protocol handler (same thing the website uses).
const ROBLOX_APP_URI: &str = "roblox-player:1+launchmode:app";
const ROBLOX_WEB: &str = "https://www.roblox.com/home";

type Shared = Arc<Mutex<Settings>>;

static TOAST_GEN: AtomicU32 = AtomicU32::new(0);

// ----------------------------------------------------------------------------- updates

/// Installer of a newer version, downloaded and ready to run.
static PENDING_UPDATE: Mutex<Option<PathBuf>> = Mutex::new(None);
/// A check/download is running.
static UPDATE_BUSY: AtomicU32 = AtomicU32::new(0);

/// Checks GitHub for a newer release and downloads it in the background.
/// `manual` = started from the Settings button (reports "up to date" / errors).
fn check_for_updates(weak: slint::Weak<MainWindow>, manual: bool) {
    if UPDATE_BUSY.swap(1, Ordering::SeqCst) == 1 {
        return;
    }
    if manual {
        if let Some(ui) = weak.upgrade() {
            ui.set_update_status("Checking for updates…".into());
        }
    }
    std::thread::spawn(move || {
        let result = updater::check().and_then(|r| match r {
            None => Ok(None),
            Some(rel) => {
                let w = weak.clone();
                let v = rel.version.clone();
                let _ = w.upgrade_in_event_loop(move |ui| ui.set_update_status(format!("Downloading v{v}…").into()));
                updater::download(&rel).map(|p| Some((rel, p)))
            }
        });
        UPDATE_BUSY.store(0, Ordering::SeqCst);
        let _ = weak.upgrade_in_event_loop(move |ui| match result {
            Ok(Some((rel, path))) => {
                sys::log(&format!("Update v{} downloaded", rel.version));
                *PENDING_UPDATE.lock().unwrap() = Some(path);
                ui.set_update_version(rel.version.clone().into());
                ui.set_update_status(format!("Version {} is ready to install", rel.version).into());
                ui.set_update_prompt(true);
            }
            Ok(None) => {
                ui.set_update_status(format!("You're on the latest version (v{})", updater::CURRENT).into());
                if manual {
                    toast(&ui, "HyperShade is up to date");
                }
            }
            Err(e) => {
                sys::log(&format!("Update check failed: {e}"));
                ui.set_update_status("Couldn't check for updates".into());
                if manual {
                    toast(&ui, "Couldn't check for updates - are you online?");
                }
            }
        });
    });
}

/// Installs the latest versions of managed backends (LunarShade) in the background.
/// If a LunarShade version was selected (or nothing was), the new version is selected.
fn update_backends(weak: slint::Weak<MainWindow>, shared: Shared) {
    static BUSY: AtomicU32 = AtomicU32::new(0);
    if BUSY.swap(1, Ordering::SeqCst) == 1 {
        return;
    }
    std::thread::spawn(move || {
        let notify = weak.clone();
        let installed = backend_updates::sync_all(&move |name: &str| {
            let msg = format!("Downloading {name}…");
            let _ = notify.upgrade_in_event_loop(move |ui| toast(&ui, &msg));
        });
        // ReShade: fetch a newer version from reshade.me, then put it into every backend that uses it
        let new_reshade = reshade_update::check().unwrap_or_else(|e| {
            sys::log(&format!("ReShade update check failed: {e}"));
            None
        });
        let reshade_folders = reshade_update::apply_to_backends();
        BUSY.store(0, Ordering::SeqCst);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_reshade_version(reshade_update::current_version().into());
            if new_reshade.is_some() || reshade_folders > 0 {
                toast(&ui, &format!("ReShade updated to {}", reshade_update::current_version()));
            }
            let current = shared.lock().unwrap().backend.clone();
            for name in &installed {
                let family = name.split(" v").next().unwrap_or(name).to_lowercase();
                let follows = current.as_deref().map(|c| c.to_lowercase().starts_with(&family)).unwrap_or(true);
                if follows {
                    select_backend(&ui, &shared, name);
                }
                toast(&ui, &format!("{name} installed"));
            }
            if installed.is_empty() {
                // an old version may have been removed: keep the list current
                let s = shared.lock().unwrap().clone();
                refresh(&ui, &s);
            }
        });
    });
}

/// An MV zip install is running.
static MV_BUSY: AtomicU32 = AtomicU32::new(0);
/// MV zips that failed to install (not retried by the Downloads watcher).
static MV_FAILED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Installs an MV zip in the background and selects it if MV was the selected backend.
/// `manual` = the user picked the file (installs even if it isn't newer, reports everything).
fn install_mv(weak: slint::Weak<MainWindow>, shared: Shared, zip: PathBuf, manual: bool) {
    if MV_BUSY.swap(1, Ordering::SeqCst) == 1 {
        return;
    }
    if let Some(ui) = weak.upgrade() {
        toast(&ui, "Installing MV…");
    }
    std::thread::spawn(move || {
        let result = backend_updates::install_mv_zip(&zip, !manual);
        MV_BUSY.store(0, Ordering::SeqCst);
        let _ = weak.upgrade_in_event_loop(move |ui| match result {
            Ok(backend_updates::MvResult::Installed(name)) => {
                let current = shared.lock().unwrap().backend.clone();
                let follows = current.as_deref().map(|c| c.to_lowercase().starts_with("mv ")).unwrap_or(true);
                if follows || manual {
                    select_backend(&ui, &shared, &name);
                } else {
                    let s = shared.lock().unwrap().clone();
                    refresh(&ui, &s);
                }
                toast(&ui, &format!("{name} installed"));
            }
            Ok(backend_updates::MvResult::AlreadyCurrent(name)) => {
                if manual {
                    toast(&ui, &format!("{name} is already installed"));
                }
            }
            Err(e) => {
                MV_FAILED.lock().unwrap().push(zip);
                toast(&ui, &e);
            }
        });
    });
}

/// Looks for a newer MV zip in Downloads and installs it.
fn watch_mv_downloads(weak: slint::Weak<MainWindow>, shared: Shared) {
    if MV_BUSY.load(Ordering::SeqCst) == 1 {
        return;
    }
    if let Some(zip) = backend_updates::mv_zip_in_downloads() {
        if !MV_FAILED.lock().unwrap().contains(&zip) {
            install_mv(weak, shared, zip, false);
        }
    }
}

/// Runs the downloaded installer. Returns true if it started (the app should then exit).
fn install_pending_update(relaunch: bool) -> bool {
    let Some(path) = PENDING_UPDATE.lock().unwrap().take() else { return false };
    match updater::run_installer(&path, relaunch) {
        Ok(()) => true,
        Err(e) => {
            sys::log(&format!("Could not start the update installer: {e}"));
            false
        }
    }
}

// ----------------------------------------------------------------------------- helpers

fn toast(ui: &MainWindow, msg: &str) {
    sys::log(msg);
    ui.set_status_text(SharedString::from(msg));
    let gen = TOAST_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let weak = ui.as_weak();
    slint::Timer::single_shot(Duration::from_secs(5), move || {
        if TOAST_GEN.load(Ordering::SeqCst) == gen {
            if let Some(ui) = weak.upgrade() {
                ui.set_status_text(SharedString::new());
            }
        }
    });
}

fn file_name(p: &str) -> String {
    Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string())
}

fn is_restricted_reshade_target(path: &str) -> bool {
    if file_name(path).eq_ignore_ascii_case("robloxplayerbeta.exe") {
        return true;
    }
    // never point ReShade at the launcher itself
    match (std::env::current_exe().ok().and_then(|e| std::fs::canonicalize(e).ok()), std::fs::canonicalize(path).ok()) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// The shader tool that ships with HyperShade is the default ReShade target.
fn reshade_target(s: &settings::Settings) -> Option<String> {
    if is_file(&s.reshade_target_exe_path) {
        let p = s.reshade_target_exe_path.clone().unwrap_or_default();
        if !is_restricted_reshade_target(&p) {
            return Some(p);
        }
    }
    backends::selected(s).map(|b| b.exe.to_string_lossy().into_owned())
}

fn greeting_for(hour: u32) -> &'static str {
    match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    }
}

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// Push everything derived from `Settings` + the disk into the UI.
fn refresh(ui: &MainWindow, s: &Settings) {
    let roblox_ok = is_file(&s.roblox_exe_path);
    let all_backends = backends::scan();
    let backend = backends::pick(&all_backends, s);
    let lunar = backend.as_ref().map(|b| b.exe.clone());
    let lunar_ok = lunar.is_some();
    let reshade_ok = reshade_installed(s);
    let t = sys::local_time();
    let month = MONTHS[((t.month.max(1) - 1) % 12) as usize];
    let weekday = DAYS[(t.dow % 7) as usize];

    let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_else(|_| "there".into());
    let initial = user.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "L".into());

    ui.set_app_version(VERSION.into());
    ui.set_user_name(user.clone().into());
    ui.set_user_initial(initial.into());
    ui.set_greeting(format!("{}, {}", greeting_for(t.hour), user).into());
    ui.set_date_day(format!("{:02}", t.day).into());
    ui.set_date_weekday(weekday.into());
    ui.set_date_month_year(format!("{} {}", month, t.year).into());
    ui.set_subtitle(
        format!(
            "{}, {} {}  ·  {}",
            weekday,
            month,
            t.day,
            if roblox_ok && lunar_ok { "everything is in place" } else { "a couple of things need attention" }
        )
        .into(),
    );

    ui.set_roblox_ok(roblox_ok);
    ui.set_roblox_detail(
        if roblox_ok {
            format!("Detected  ·  {}", s.roblox_exe_path.clone().unwrap_or_default())
        } else {
            "Not detected - open Settings to detect or browse".to_string()
        }
        .into(),
    );
    ui.set_lunar_ok(lunar_ok);
    ui.set_backend_names(slint::ModelRc::new(slint::VecModel::from(
        all_backends.iter().map(|b| SharedString::from(b.name.as_str())).collect::<Vec<_>>(),
    )));
    ui.set_backend_current(backend.as_ref().map(|b| b.name.as_str()).unwrap_or("None").into());
    ui.set_lunar_detail(
        match &lunar {
            Some(p) => p.to_string_lossy().into_owned(),
            None => "No backend found. Put one in the Backends folder.".to_string(),
        }
        .into(),
    );
    ui.set_reshade_ok(reshade_ok);
    ui.set_reshade_version(reshade_update::current_version().into());
    ui.set_reshade_detail(
        if reshade_ok {
            "Installed  ·  ReShade is in the shader tool folder".to_string()
        } else {
            "Not installed yet".to_string()
        }
        .into(),
    );
    ui.set_target_detail(
        reshade_target(s).unwrap_or_else(|| "HyperShade shader tool not found".to_string()).into(),
    );

    let count = roblox_ok as u32 + lunar_ok as u32 + reshade_ok as u32;
    let pct: u32 = match count {
        0 => 0,
        1 => 33,
        2 => 67,
        _ => 100,
    };
    ui.set_ready_pct(pct as i32);
    ui.set_ring_image(gfx::ring(pct as f32 / 100.0, 352));
    ui.set_launch_ready(roblox_ok && lunar_ok);

    let q = SEARCH.lock().unwrap().trim().to_lowercase();
    let fx_root = effects_dir(s);
    let library = LIBRARY.lock().unwrap().clone();
    let expanded = EXPANDED.lock().unwrap().clone();
    let busy = FX_BUSY.lock().unwrap().clone();
    let mut items: Vec<EffectItem> = Vec::new();
    let mut total = 0usize;
    let mut shown = 0usize;
    if let Some(packs) = &library {
        for pack in packs {
            total += pack.effects.len();
            let name = display_name(&pack.id);
            let pack_match = !q.is_empty() && (pack.id.to_lowercase().contains(&q) || name.to_lowercase().contains(&q));
            let hits: Vec<&(String, String)> = pack
                .effects
                .iter()
                .filter(|(_, n)| q.is_empty() || pack_match || n.to_lowercase().contains(&q))
                .collect();
            if !q.is_empty() && hits.is_empty() {
                continue;
            }
            shown += hits.len();
            let installed = fx_root.as_deref().map(|f| pack_installed(f, pack)).unwrap_or(false);
            let fx: Vec<FxItem> = hits
                .iter()
                .map(|(rel, n)| {
                    let enabled = match (&fx_root, installed) {
                        (Some(f), true) => pack_dest(f, &pack.id).join(rel).is_file(),
                        _ => true,
                    };
                    FxItem { rel: rel.clone().into(), name: n.clone().into(), enabled }
                })
                .collect();
            items.push(EffectItem {
                id: pack.id.clone().into(),
                name: name.into(),
                desc: format!("{} effects", pack.effects.len()).into(),
                installed,
                busy: busy.as_deref() == Some(pack.id.as_str()),
                fx: slint::ModelRc::new(slint::VecModel::from(fx)),
                expanded: !q.is_empty() || expanded.iter().any(|x| x == &pack.id),
            });
        }
    }
    ui.set_effects(slint::ModelRc::new(slint::VecModel::from(items)));
    ui.set_fx_busy(busy.is_some());
    let status: String = if library.is_none() {
        if library_zip(s).is_some() {
            "Preparing the ReShade effects library…".to_string()
        } else {
            "Click Choose library zip… and pick reshade-shaders.zip.".to_string()
        }
    } else if fx_root.is_none() {
        "Install ReShade first on the ReShade setup page, then add effects here.".to_string()
    } else if q.is_empty() {
        format!(
            "{total} effects in the library. Installed packs go into {}",
            fx_root.as_ref().map(|d| d.display().to_string()).unwrap_or_default()
        )
    } else {
        format!("{shown} of {total} effects match \"{q}\".")
    };
    ui.set_effects_status(status.into());

    ui.set_lean_reshade(s.lean_reshade);
    ui.set_show_fps(s.show_fps);
    ui.set_menu_key(menu_key_label(current_menu_key(s)).into());
    ui.set_menu_key_locked(menu_key_locked_for(s));
    ui.set_reshade_enabled(reshade_dir(s).map(|d| d.join("dxgi.dll").is_file()).unwrap_or(false));
    ui.set_auto_launch(s.auto_launch);
}

// ----------------------------------------------------------------------------- actions

fn launch_roblox(ui: &MainWindow, shared: &Shared) {
    let s = shared.lock().unwrap().clone();
    enforce_menu_style(&s);

    // 1) Roblox, through its normal launch protocol (falls back to the website).
    let opened = sys::shell_open(ROBLOX_APP_URI, None, None).or_else(|_| sys::shell_open(ROBLOX_WEB, None, None));
    if let Err(e) = opened {
        toast(ui, &format!("Could not open Roblox: {e}"));
        return;
    }

    // 2) the selected backend alongside it.
    if !s.auto_launch {
        toast(ui, "Roblox opened (shader tool auto-start is off)");
        return;
    }
    match backends::selected(&s) {
        None => toast(ui, "Roblox opened - no backend found in the Backends folder"),
        Some(backend) => {
            // Seconds to wait once Roblox is detected (backend.json can override).
            let after = backend.delay_secs.unwrap_or(2);
            toast(ui, "Waiting for Roblox to open…");
            let weak = ui.as_weak();
            std::thread::spawn(move || {
                // 1) watch for the Roblox game window to appear (up to 5 minutes)
                if backend.wait_for_roblox {
                    let started = std::time::Instant::now();
                    while !sys::is_roblox_window_open() {
                        if started.elapsed() > Duration::from_secs(300) {
                            let name = backend.name.clone();
                            let _ = weak.upgrade_in_event_loop(move |ui| {
                                toast(&ui, &format!("Roblox did not open within 5 minutes - {name} was not started"));
                            });
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(250));
                    }
                }
                // 2) short pause so Roblox can finish creating its window
                std::thread::sleep(Duration::from_secs(after));
                let _ = weak.upgrade_in_event_loop(move |ui| start_backend(&ui, &backend));
            });
        }
    }
}

fn start_backend(ui: &MainWindow, b: &backends::Backend) {
    match sys::shell_open_as(&b.exe.to_string_lossy(), b.args.as_deref(), Some(&b.work_dir), b.run_as_admin) {
        Ok(()) => {
            toast(ui, &format!("Roblox + {} launched", b.name));
            ensure_running(ui, b);
        }
        Err(e) => toast(ui, &format!("Could not start {}: {e}", b.name)),
    }
}

/// For each `start_after` / `ensure_running` program of the backend: wait, then start it
/// (`ensure_running` only if it isn't running yet).
fn ensure_running(ui: &MainWindow, b: &backends::Backend) {
    let admin = b.run_as_admin;
    for item in b.ensure_running.clone() {
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(item.after_secs));
            let name = item.exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if name.is_empty() || (!item.always && sys::is_process_running(&name)) {
                return;
            }
            let dir = item.exe.parent().map(|p| p.to_path_buf());
            let result = sys::shell_open_as(&item.exe.to_string_lossy(), None, dir.as_deref(), admin);
            let _ = weak.upgrade_in_event_loop(move |ui| match result {
                Ok(()) if item.always => toast(&ui, &format!("Started {name}")),
                Ok(()) => toast(&ui, &format!("{name} hadn't opened, so HyperShade started it")),
                Err(e) => toast(&ui, &format!("Could not start {name}: {e}")),
            });
        });
    }
}

fn select_backend(ui: &MainWindow, shared: &Shared, name: &str) {
    {
        let mut s = shared.lock().unwrap();
        s.backend = Some(name.to_string());
        s.reshade_target_exe_path = None; // ReShade follows the selected backend
        s.save();
    }
    let s = shared.lock().unwrap().clone();
    enforce_menu_style(&s);
    refresh(ui, &s);
    toast(ui, &format!("Backend: {name}"));
}

fn open_backends_folder() {
    let roots = backends::roots();
    // prefer the folder next to the exe when it exists, otherwise the app data one
    let dir = roots.iter().rev().find(|d| d.is_dir()).cloned().unwrap_or_else(|| roots[0].clone());
    let _ = std::fs::create_dir_all(&dir);
    let _ = sys::shell_open(&dir.to_string_lossy(), None, None);
}

fn pick_exe(title: &str) -> Option<PathBuf> {
    sys::pick_file(title, "Applications (*.exe)")
}

fn download_reshade(ui: &MainWindow, shared: &Shared, then_run_setup: bool) {
    if ui.get_busy() {
        return;
    }
    ui.set_busy(true);
    let version = reshade_update::current_version();
    ui.set_install_status(format!("Downloading official ReShade {version} from reshade.me…").into());
    sys::log("Downloading ReShade setup");

    let dest_dir = settings::data_dir().join("Downloads");
    let dest = dest_dir.join(format!("ReShade_Setup_{version}.exe"));
    let weak = ui.as_weak();
    let shared = shared.clone();
    std::thread::spawn(move || {
        let _ = std::fs::create_dir_all(&dest_dir);
        let result = sys::download(&reshade_update::setup_url(&version), &dest).and_then(|_| {
            let len = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
            if len < 250_000 {
                let _ = std::fs::remove_file(&dest);
                Err("the downloaded file was unexpectedly small, so it was discarded".to_string())
            } else {
                Ok(())
            }
        });
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_busy(false);
            match result {
                Ok(()) => {
                    {
                        let mut s = shared.lock().unwrap();
                        s.reshade_setup_path = Some(dest.to_string_lossy().into_owned());
                        s.save();
                        refresh(&ui, &s);
                    }
                    ui.set_install_status(format!("Official ReShade {version} downloaded.").into());
                    toast(&ui, "ReShade setup downloaded");
                    if then_run_setup {
                        run_reshade_setup(&ui, &shared);
                    }
                }
                Err(e) => {
                    ui.set_install_status(
                        format!("Download failed: {e}. You can also grab it from reshade.me and use \"Choose existing\".")
                            .into(),
                    );
                    toast(&ui, "ReShade download failed");
                }
            }
        });
    });
}

fn run_reshade_setup(ui: &MainWindow, shared: &Shared) {
    let target = {
        let s = shared.lock().unwrap();
        match reshade_target(&s) {
            Some(t) => t,
            None => {
                ui.set_install_status("HyperShade could not find its shader tool. Reinstall HyperShade.".into());
                return;
            }
        }
    };
    if is_restricted_reshade_target(&target) {
        ui.set_install_status("That target is not supported by this ReShade setup.".into());
        return;
    }
    let dir = match Path::new(&target).parent() {
        Some(d) => d.to_path_buf(),
        None => return,
    };
    match install_reshade_files(&dir) {
        Ok(()) => {
            {
                let s = shared.lock().unwrap().clone();
                let _ = apply_menu_style(&dir, s.dark_mode, s.accent as usize);
                let _ = apply_performance(&dir, s.lean_reshade, s.show_fps, s.menu_key);
            }
            let s = shared.lock().unwrap().clone();
            refresh(ui, &s);
            ui.set_install_status("ReShade installed. Add effects on the Effects tab.".into());
            toast(ui, "ReShade installed");
        }
        Err(e) => {
            ui.set_install_status(format!("ReShade install failed: {e}").into());
            toast(ui, "ReShade install failed");
        }
    }
}

/// Copies ReShade's DLL, config and core effects into the target folder.
fn install_reshade_files(dir: &Path) -> Result<(), String> {
    // Some backends ship their own modified ReShade (e.g. PrismShade). Never replace that DLL or
    // its settings: only add the files it is missing.
    let own_reshade = has_own_reshade(dir);
    for (rel, bytes) in reshade_bundle::FILES {
        let dst = dir.join(rel);
        if own_reshade && (dst.exists() || *rel == "dxgi.dll") {
            continue;
        }
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&dst, bytes).map_err(|e| format!("{}: {e}", dst.display()))?;
    }
    // A newer ReShade downloaded from reshade.me replaces the bundled DLL.
    if own_reshade {
        sys::log("This backend has its own ReShade, so its dxgi.dll was kept");
    } else if let Some(newer) = reshade_update::latest_dll() {
        std::fs::copy(&newer, dir.join("dxgi.dll")).map_err(|e| format!("dxgi.dll: {e}"))?;
    }
    sys::log("ReShade installed into the shader tool folder");
    Ok(())
}

/// ReShade counts as installed when its DXGI DLL is next to the shader tool.
fn reshade_installed(s: &Settings) -> bool {
    reshade_target(s)
        .and_then(|t| Path::new(&t).parent().map(|p| p.to_path_buf()))
        .map(|d| d.join("dxgi.dll").is_file() || d.join("dxgi.dll.off").is_file())
        .unwrap_or(false)
}

// ----------------------------------------------------------------------------- main

fn main() -> Result<(), slint::PlatformError> {
    let mut first = Settings::load();
    first.launch_delay_secs = first.launch_delay_secs.clamp(10, 30);
    let shared: Shared = Arc::new(Mutex::new(first));

    // Auto-detect Roblox on start (cheap directory scan).
    {
        let mut s = shared.lock().unwrap();
        if let Some(p) = detect_roblox() {
            if s.roblox_exe_path.as_deref() != Some(p.as_str()) {
                s.roblox_exe_path = Some(p);
                s.save();
            }
        }
    }

    let ui = MainWindow::new()?;
    {
        let s = shared.lock().unwrap();
        theme::apply(&ui, s.dark_mode, s.accent as usize);
        refresh(&ui, &s);
    }

    // ---- window chrome
    {
        let w = ui.as_weak();
        ui.on_minimize(move || {
            if let Some(ui) = w.upgrade() {
                ui.window().set_minimized(true);
            }
        });
        let w = ui.as_weak();
        ui.on_close_app(move || {
            if let Some(ui) = w.upgrade() {
                let _ = ui.hide();
            }
        });
        let w = ui.as_weak();
        ui.on_install_update(move || {
            if install_pending_update(true) {
                if let Some(ui) = w.upgrade() {
                    let _ = ui.hide();
                }
                let _ = slint::quit_event_loop();
            } else if let Some(ui) = w.upgrade() {
                ui.set_update_prompt(false);
                toast(&ui, "Couldn't start the update - try again from Settings");
            }
        });
        let w = ui.as_weak();
        ui.on_dismiss_update(move || {
            if let Some(ui) = w.upgrade() {
                ui.set_update_prompt(false);
                toast(&ui, "The update will install when you close HyperShade");
            }
        });
        let w = ui.as_weak();
        ui.on_check_updates(move || {
            if PENDING_UPDATE.lock().unwrap().is_some() {
                if let Some(ui) = w.upgrade() {
                    ui.set_update_prompt(true);
                }
                return;
            }
            check_for_updates(w.clone(), true);
        });
        let w = ui.as_weak();
        ui.on_move_window(move |dx, dy| {
            if let Some(ui) = w.upgrade() {
                let win = ui.window();
                let sf = win.scale_factor();
                let p = win.position();
                win.set_position(slint::PhysicalPosition::new(
                    p.x + (dx * sf).round() as i32,
                    p.y + (dy * sf).round() as i32,
                ));
            }
        });
    }

    // ---- effects library
    {
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_install_effect(move |id| {
            if let Some(ui) = w.upgrade() {
                install_one(&ui, &sh, id.as_str());
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_remove_effect(move |id| {
            if let Some(ui) = w.upgrade() {
                remove_one(&ui, &sh, id.as_str());
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_toggle_expand(move |id| {
            if let Some(ui) = w.upgrade() {
                toggle_expand(&ui, &sh, id.as_str());
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_toggle_fx(move |id, rel| {
            if let Some(ui) = w.upgrade() {
                toggle_fx(&ui, &sh, id.as_str(), rel.as_str());
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_search_changed(move |text| {
            *SEARCH.lock().unwrap() = text.to_string();
            if let Some(ui) = w.upgrade() {
                let s = sh.lock().unwrap().clone();
                refresh(&ui, &s);
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_install_all(move || {
            if let Some(ui) = w.upgrade() {
                install_all(&ui, &sh);
            }
        });
    }

    {
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_choose_library(move || {
            if let Some(ui) = w.upgrade() {
                choose_library(&ui, &sh);
            }
        });
    }

    // ---- performance
    {
        let sh = shared.clone();
        ui.on_set_show_fps(move |on| {
            let mut s = sh.lock().unwrap();
            s.show_fps = on;
            s.save();
            enforce_menu_style(&s);
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_set_menu_key(move |text, ctrl, shift, alt| {
            let Some(ui) = w.upgrade() else { return };
            let Some(vk) = slint_key_to_vk(&text) else {
                toast(&ui, "That key can't be used for the ReShade menu. Try another one.");
                return;
            };
            if vk == 0x1B {
                return;
            }
            let key = [vk, ctrl as u32, shift as u32, alt as u32];
            let mut s = sh.lock().unwrap();
            if menu_key_locked_for(&s) {
                toast(&ui, "LunarShade's menu key is always Home");
                return;
            }
            s.menu_key = Some(key);
            s.save();
            enforce_menu_style(&s);
            let label = menu_key_label(key);
            ui.set_menu_key(label.clone().into());
            toast(&ui, &format!("ReShade menu key set to {label}. Restart Roblox if it's open."));
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_reset_menu_key(move || {
            let Some(ui) = w.upgrade() else { return };
            let mut s = sh.lock().unwrap();
            if menu_key_locked_for(&s) {
                return;
            }
            s.menu_key = Some(DEFAULT_MENU_KEY);
            s.save();
            enforce_menu_style(&s);
            ui.set_menu_key(menu_key_label(DEFAULT_MENU_KEY).into());
            toast(&ui, "ReShade menu key reset to Home");
        });
        let sh = shared.clone();
        ui.on_set_lean(move |on| {
            let mut s = sh.lock().unwrap();
            s.lean_reshade = on;
            s.save();
            enforce_menu_style(&s);
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_set_reshade_enabled(move |on| {
            if let Some(ui) = w.upgrade() {
                set_reshade_enabled(&ui, &sh, on);
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_disable_all_effects(move || {
            if let Some(ui) = w.upgrade() {
                disable_all_effects(&ui, &sh);
            }
        });
    }

    // ---- appearance
    {
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_set_dark(move |dark| {
            let mut s = sh.lock().unwrap();
            s.dark_mode = dark;
            s.save();
            enforce_menu_style(&s);
            if let Some(ui) = w.upgrade() {
                theme::apply(&ui, s.dark_mode, s.accent as usize);
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_set_accent(move |i| {
            let mut s = sh.lock().unwrap();
            s.accent = i.max(0) as u32;
            s.save();
            enforce_menu_style(&s);
            if let Some(ui) = w.upgrade() {
                theme::apply(&ui, s.dark_mode, s.accent as usize);
            }
        });
    }

    // ---- launch
    {
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_launch_roblox(move || {
            if let Some(ui) = w.upgrade() {
                launch_roblox(&ui, &sh);
            }
        });
    }

    // ---- ReShade page
    {
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_download_reshade(move || {
            if let Some(ui) = w.upgrade() {
                download_reshade(&ui, &sh, false);
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_choose_setup(move || {
            if let Some(ui) = w.upgrade() {
                if let Some(p) = pick_exe("Select the official ReShade installer") {
                    let mut s = sh.lock().unwrap();
                    s.reshade_setup_path = Some(p.to_string_lossy().into_owned());
                    s.save();
                    refresh(&ui, &s);
                    ui.set_install_status("ReShade installer selected.".into());
                }
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_browse_target(move || {
            if let Some(ui) = w.upgrade() {
                if let Some(p) = pick_exe("Select a standalone application's executable") {
                    let p = p.to_string_lossy().into_owned();
                    if is_restricted_reshade_target(&p) {
                        ui.set_install_status(
                            "That target is not supported by this companion's ReShade setup. Choose another application."
                                .into(),
                        );
                        return;
                    }
                    let mut s = sh.lock().unwrap();
                    s.reshade_target_exe_path = Some(p);
                    s.save();
                    refresh(&ui, &s);
                    ui.set_install_status("Target saved. ReShade setup will open with it preselected.".into());
                }
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_run_setup(move || {
            if let Some(ui) = w.upgrade() {
                run_reshade_setup(&ui, &sh);
            }
        });
        ui.on_open_reshade_site(|| {
            let _ = sys::shell_open("https://reshade.me/", None, None);
        });
    }

    // ---- Settings page
    {
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_detect_roblox(move || {
            if let Some(ui) = w.upgrade() {
                let found = detect_roblox();
                let mut s = sh.lock().unwrap();
                match found {
                    Some(p) => {
                        s.roblox_exe_path = Some(p);
                        s.save();
                        refresh(&ui, &s);
                        toast(&ui, "Roblox Player detected");
                    }
                    None => toast(&ui, "Roblox Player was not found - use Browse"),
                }
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_browse_roblox(move || {
            if let Some(ui) = w.upgrade() {
                if let Some(p) = sys::pick_file("Select RobloxPlayerBeta.exe", "Roblox Player (*.exe)") {
                    let p = p.to_string_lossy().into_owned();
                    if !file_name(&p).eq_ignore_ascii_case("RobloxPlayerBeta.exe") {
                        toast(&ui, "Please select RobloxPlayerBeta.exe");
                        return;
                    }
                    let mut s = sh.lock().unwrap();
                    s.roblox_exe_path = Some(p);
                    s.save();
                    refresh(&ui, &s);
                    toast(&ui, "Roblox Player path saved");
                }
            }
        });
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_select_backend(move |name| {
            if let Some(ui) = w.upgrade() {
                select_backend(&ui, &sh, name.as_str());
            }
        });
        ui.on_open_backends_folder(open_backends_folder);
        let sh = shared.clone();
        ui.on_set_auto_launch(move |on| {
            let mut s = sh.lock().unwrap();
            s.auto_launch = on;
            s.save();
        });
        ui.on_open_activity_log(|| {
            let log = settings::data_dir().join("activity.log");
            if !log.exists() {
                sys::log("Activity log opened");
            }
            let _ = sys::shell_open(&log.to_string_lossy(), None, None);
        });
    }

    // ---- live memory readout + sparkline (one tiny sample every 2s)
    let history: Rc<RefCell<VecDeque<f32>>> = Rc::new(RefCell::new(VecDeque::with_capacity(32)));
    let sample = {
        let w = ui.as_weak();
        let history = history.clone();
        move || {
            let Some(ui) = w.upgrade() else { return };
            let mb = sys::working_set_bytes().map(|b| b as f32 / 1_048_576.0).unwrap_or(0.0);
            let mut h = history.borrow_mut();
            if h.len() >= 30 {
                h.pop_front();
            }
            h.push_back(mb);
            if h.len() == 1 {
                h.push_back(mb);
            }
            let vals: Vec<f32> = h.iter().copied().collect();
            ui.set_ram_text(format!("{:.1} MB", mb).into());
            ui.set_spark_image(gfx::sparkline(&vals, 240, 68));
        }
    };
    sample();
    let timer = slint::Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_secs(2), sample);

    {
        let w = ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(400), move || {
            if let Some(u) = w.upgrade() {
                round_corners(&u);
            }
        });
    }
    enforce_menu_style(&shared.lock().unwrap());
    ensure_library(ui.as_weak(), shared.clone(), false);
    sys::log(&format!("HyperShade v{} started", updater::CURRENT));

    // ---- updates: check shortly after start, then every 6 hours
    updater::clean_old();
    {
        let w = ui.as_weak();
        let sh = shared.clone();
        slint::Timer::single_shot(Duration::from_secs(1), move || {
            check_for_updates(w.clone(), false);
            update_backends(w, sh);
        });
    }
    // ---- MV: install new zips that show up in Downloads (checked every 5 seconds)
    let mv_timer = slint::Timer::default();
    {
        let w = ui.as_weak();
        let sh = shared.clone();
        mv_timer.start(TimerMode::Repeated, Duration::from_secs(5), move || watch_mv_downloads(w.clone(), sh.clone()));
    }
    {
        let w = ui.as_weak();
        let sh = shared.clone();
        ui.on_install_mv_zip(move || {
            let start = backend_updates::downloads_dir();
            if let Some(zip) = sys::pick_zip_in("Select the MV zip from Discord", start.as_deref()) {
                MV_FAILED.lock().unwrap().retain(|p| p != &zip);
                install_mv(w.clone(), sh.clone(), zip, true);
            }
        });
    }
    let update_timer = slint::Timer::default();
    {
        let w = ui.as_weak();
        let sh = shared.clone();
        // every 30 minutes
        update_timer.start(TimerMode::Repeated, Duration::from_secs(30 * 60), move || {
            if PENDING_UPDATE.lock().unwrap().is_none() {
                check_for_updates(w.clone(), false);
            }
            update_backends(w.clone(), sh.clone());
        });
    }

    let result = ui.run();
    // An update the user put off installs quietly once the app is closed.
    install_pending_update(false);
    result
}

// ============================================================ effects + window shape







static FX_BUSY: Mutex<Option<String>> = Mutex::new(None);

/// ReShade keeps effects in <target folder>\reshade-shaders next to the app it is installed into.
fn effects_dir(s: &Settings) -> Option<PathBuf> {
    let target = reshade_target(s)?;
    Path::new(&target).parent().map(|p| p.join("reshade-shaders"))
}



fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)?.flatten() {
        let to = dst.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &to)?;
        } else {
            std::fs::copy(e.path(), &to)?;
        }
    }
    Ok(())
}




/// Clip the frameless window to a rounded rectangle so its corners are rounded on screen.
#[cfg(windows)]
fn round_corners(_ui: &MainWindow) {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    // Windows 11 rounds the window in the compositor. Applied once, no region clipping.
    let title: Vec<u16> = "HyperShade".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return;
        }
        let pref = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as _,
            &pref as *const _ as *const std::ffi::c_void,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

#[cfg(not(windows))]
fn round_corners(_ui: &MainWindow) {}

// ============================================================ per-effect toggles

/// Packs whose dropdown is open.
static EXPANDED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Every .fx effect under a pack folder. Disabled effects are stored as `<name>.fx.off`.
fn scan_fx(dir: &Path, prefix: &str, out: &mut Vec<(String, String, bool)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        let p = e.path();
        if p.is_dir() {
            scan_fx(&p, &rel, out);
        } else if let Some(stem) = name.strip_suffix(".fx") {
            out.push((rel, stem.to_string(), true));
        } else if let Some(stem) = name.strip_suffix(".fx.off") {
            let rel_on = if prefix.is_empty() { format!("{stem}.fx") } else { format!("{prefix}/{stem}.fx") };
            out.push((rel_on, stem.to_string(), false));
        }
    }
}




// ============================================================ effects library

const CORE_ID: &str = "_core";

/// The bundled ReShade shader library, scanned after it is unpacked. None until ready.
static LIBRARY: Mutex<Option<Vec<LibPack>>> = Mutex::new(None);
/// Current search text from the Effects tab.
static SEARCH: Mutex<String> = Mutex::new(String::new());

#[derive(Clone)]
struct LibPack {
    id: String,
    /// (path relative to the pack folder, display name)
    effects: Vec<(String, String)>,
}

fn library_dir() -> PathBuf {
    settings::data_dir().join("Library")
}

const LIBRARY_NAMES: &[&str] = &["ReShadeLibrary.zip", "reshade-shaders.zip"];

/// Finds the library zip: the one chosen by the user, then the app data folder, the exe's assets
/// folder, and the user's Downloads folder.
fn library_zip(s: &Settings) -> Option<PathBuf> {
    if let Some(p) = &s.library_zip_path {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let mut dirs: Vec<PathBuf> = vec![settings::data_dir()];
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("assets"))) {
        dirs.push(dir);
    }
    if let Some(home) = std::env::var_os("USERPROFILE") {
        dirs.push(PathBuf::from(home).join("Downloads"));
    }
    for dir in dirs {
        for name in LIBRARY_NAMES {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn display_name(id: &str) -> String {
    if id == CORE_ID {
        "ReShade core".to_string()
    } else {
        id.to_string()
    }
}

fn sort_fx(v: &mut Vec<(String, String)>) {
    v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
}

/// One pack per folder under Shaders, plus a core pack for loose files at the root.
fn scan_library(dir: &Path) -> Vec<LibPack> {
    let shaders = dir.join("Shaders");
    let mut core: Vec<(String, String)> = Vec::new();
    let mut folders: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&shaders) {
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                folders.push((name, p));
            } else if let Some(stem) = name.strip_suffix(".fx") {
                core.push((name.clone(), stem.to_string()));
            }
        }
    }
    let mut packs = Vec::new();
    sort_fx(&mut core);
    if !core.is_empty() {
        packs.push(LibPack { id: CORE_ID.to_string(), effects: core });
    }
    folders.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    for (id, path) in folders {
        let mut fx = Vec::new();
        scan_fx(&path, "", &mut fx);
        let mut effects: Vec<(String, String)> = fx.into_iter().map(|(rel, name, _)| (rel, name)).collect();
        sort_fx(&mut effects);
        if !effects.is_empty() {
            packs.push(LibPack { id, effects });
        }
    }
    packs
}

/// Unpacks the library in the background, then scans it and refreshes the tab.
/// With `force`, an existing unpacked copy is replaced.
fn ensure_library(weak: slint::Weak<MainWindow>, shared: Shared, force: bool) {
    let zip_hint = library_zip(&shared.lock().unwrap());
    std::thread::spawn(move || {
        let dir = library_dir();
        if force {
            let _ = std::fs::remove_dir_all(&dir);
        }
        let err: Option<String> = if dir.join("Shaders").is_dir() {
            None
        } else {
            match zip_hint {
                None => Some("no ReShade library zip found. Click Choose library zip…".to_string()),
                Some(zip) => {
                    let _ = std::fs::create_dir_all(&dir);
                    sys::extract_zip(&zip, &dir).err().map(|e| format!("could not unpack the zip: {e}"))
                }
            }
        };
        let packs = if err.is_none() { scan_library(&dir) } else { Vec::new() };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if let Some(e) = err {
                toast(&ui, &format!("Effects library: {e}"));
            }
            *LIBRARY.lock().unwrap() = Some(packs);
            let s = shared.lock().unwrap().clone();
            refresh(&ui, &s);
        });
    });
}

/// Lets the user pick the library zip, saves the choice, and loads it again.
fn choose_library(ui: &MainWindow, shared: &Shared) {
    if FX_BUSY.lock().unwrap().is_some() {
        toast(ui, "Wait for the current install to finish");
        return;
    }
    let Some(zip) = sys::pick_zip("Choose the ReShade library zip (reshade-shaders.zip)") else { return };
    {
        let mut s = shared.lock().unwrap();
        s.library_zip_path = Some(zip.to_string_lossy().into_owned());
        s.save();
    }
    *LIBRARY.lock().unwrap() = None;
    let s = shared.lock().unwrap().clone();
    refresh(ui, &s);
    toast(ui, "Loading the effects library…");
    ensure_library(ui.as_weak(), shared.clone(), true);
}

/// Where a pack's effects live in the ReShade folder. The core pack lives at the Shaders root.
fn pack_dest(fx: &Path, id: &str) -> PathBuf {
    if id == CORE_ID {
        fx.join("Shaders")
    } else {
        fx.join("Shaders").join(id)
    }
}

fn pack_installed(fx: &Path, pack: &LibPack) -> bool {
    let dest = pack_dest(fx, &pack.id);
    if pack.id == CORE_ID {
        pack.effects
            .iter()
            .all(|(rel, _)| dest.join(rel).is_file() || dest.join(format!("{rel}.off")).is_file())
    } else {
        dest.is_dir()
    }
}

fn copy_files(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
        let p = entry.path();
        if p.is_file() {
            std::fs::copy(&p, dst.join(entry.file_name())).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn install_pack(lib: &Path, fx: &Path, id: &str) -> Result<(), String> {
    if id == CORE_ID {
        copy_files(&lib.join("Shaders"), &pack_dest(fx, id))?;
        copy_files(&lib.join("Textures"), &fx.join("Textures"))?;
        return Ok(());
    }
    // Most packs include the core headers, so make sure they are there first.
    if !fx.join("Shaders").join("ReShade.fxh").is_file() {
        install_pack(lib, fx, CORE_ID)?;
    }
    copy_dir(&lib.join("Shaders").join(id), &pack_dest(fx, id)).map_err(|e| e.to_string())?;
    let tex = lib.join("Textures").join(id);
    if tex.is_dir() {
        copy_dir(&tex, &fx.join("Textures").join(id)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn remove_pack(fx: &Path, id: &str) {
    if id == CORE_ID {
        return;
    }
    let _ = std::fs::remove_dir_all(fx.join("Shaders").join(id));
    let _ = std::fs::remove_dir_all(fx.join("Textures").join(id));
}

/// Installs the given packs in the background, one after another.
fn start_install(ui: &MainWindow, shared: &Shared, ids: Vec<String>, label: &str) {
    if FX_BUSY.lock().unwrap().is_some() {
        toast(ui, "Another install is still running");
        return;
    }
    let s = shared.lock().unwrap().clone();
    let Some(fx) = effects_dir(&s) else {
        toast(ui, "Install ReShade first (ReShade setup page)");
        return;
    };
    if LIBRARY.lock().unwrap().is_none() {
        toast(ui, "The effects library is still loading");
        return;
    }
    let lib = library_dir();
    *FX_BUSY.lock().unwrap() = Some(label.to_string());
    refresh(ui, &s);

    let weak = ui.as_weak();
    let shared2 = shared.clone();
    let label = label.to_string();
    std::thread::spawn(move || {
        let mut failed: Vec<String> = Vec::new();
        for id in &ids {
            if let Err(e) = install_pack(&lib, &fx, id) {
                failed.push(format!("{id}: {e}"));
            }
        }
        let _ = weak.upgrade_in_event_loop(move |ui| {
            *FX_BUSY.lock().unwrap() = None;
            let s = shared2.lock().unwrap().clone();
            refresh(&ui, &s);
            match failed.first() {
                None => toast(&ui, &format!("{label} installed")),
                Some(first) => toast(&ui, &format!("{} failed. First: {first}", failed.len())),
            }
        });
    });
}

fn install_one(ui: &MainWindow, shared: &Shared, id: &str) {
    let label = display_name(id);
    start_install(ui, shared, vec![id.to_string()], &label);
}

fn install_all(ui: &MainWindow, shared: &Shared) {
    let s = shared.lock().unwrap().clone();
    let Some(fx) = effects_dir(&s) else {
        toast(ui, "Install ReShade first (ReShade setup page)");
        return;
    };
    let ids: Vec<String> = LIBRARY
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_default()
        .iter()
        .filter(|p| !pack_installed(&fx, p))
        .map(|p| p.id.clone())
        .collect();
    if ids.is_empty() {
        toast(ui, "Everything is already installed");
        return;
    }
    start_install(ui, shared, ids, "All effects");
}

fn remove_one(ui: &MainWindow, shared: &Shared, id: &str) {
    if id == CORE_ID {
        toast(ui, "The ReShade core stays installed");
        return;
    }
    let s = shared.lock().unwrap().clone();
    let Some(fx) = effects_dir(&s) else { return };
    remove_pack(&fx, id);
    refresh(ui, &s);
    toast(ui, &format!("{id} removed"));
}

fn toggle_expand(ui: &MainWindow, shared: &Shared, id: &str) {
    {
        let mut ex = EXPANDED.lock().unwrap();
        if let Some(pos) = ex.iter().position(|x| x == id) {
            ex.remove(pos);
        } else {
            ex.push(id.to_string());
        }
    }
    let s = shared.lock().unwrap().clone();
    refresh(ui, &s);
}

/// Switches one effect on or off by renaming its file to `<name>.off`.
fn toggle_fx(ui: &MainWindow, shared: &Shared, id: &str, rel: &str) {
    if id.contains("..") || rel.contains("..") {
        return;
    }
    let s = shared.lock().unwrap().clone();
    let Some(fx) = effects_dir(&s) else { return };
    let dest = pack_dest(&fx, id);
    let on = dest.join(rel);
    let off = dest.join(format!("{rel}.off"));
    let result = if on.is_file() {
        std::fs::rename(&on, &off)
    } else if off.is_file() {
        std::fs::rename(&off, &on)
    } else {
        Ok(())
    };
    if let Err(e) = result {
        toast(ui, &format!("Could not switch that effect: {e}"));
        return;
    }
    refresh(ui, &s);
    toast(ui, "Effect switched. Press Reload effects in ReShade to apply.");
}

// ============================================================ ReShade menu style

type Rgba = [f32; 4];

fn mixc(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
fn with_a(c: [f32; 3], a: f32) -> Rgba {
    [c[0], c[1], c[2], a]
}
fn fmt_rgba(c: Rgba) -> String {
    format!("{:.6},{:.6},{:.6},{:.6}", c[0], c[1], c[2], c[3])
}

/// ReShade [STYLE] entries for the in-game menu: rounded shapes plus a full custom colour set
/// (StyleIndex 4 = "Custom Advanced") built from HyperShade's accent colour and light/dark mode.
/// Colour keys are Dear ImGui's colour names, which ReShade reads from [STYLE].
fn menu_style_entries(dark: bool, accent: usize) -> Vec<(String, String)> {
    let mid = theme::accent_mid(accent);
    let acc = [((mid >> 16) & 255) as f32 / 255.0, ((mid >> 8) & 255) as f32 / 255.0, (mid & 255) as f32 / 255.0];
    let (white, black) = ([1.0, 1.0, 1.0], [0.0, 0.0, 0.0]);

    let mut colors: Vec<(&str, Rgba)> = Vec::new();
    if dark {
        let bg = mixc(acc, black, 0.90);
        let title = mixc(acc, black, 0.80);
        let text = [0.96, 0.97, 1.0];
        let bright = mixc(acc, white, 0.35);
        colors.extend_from_slice(&[
            ("Text", with_a(text, 1.0)),
            ("TextDisabled", with_a(text, 0.45)),
            ("WindowBg", with_a(bg, 0.97)),
            ("ChildBg", with_a(bg, 0.0)),
            ("PopupBg", with_a(bg, 0.98)),
            ("Border", with_a(white, 0.14)),
            ("BorderShadow", with_a(black, 0.0)),
            ("FrameBg", with_a(white, 0.07)),
            ("FrameBgHovered", with_a(white, 0.12)),
            ("FrameBgActive", with_a(white, 0.17)),
            ("TitleBg", with_a(bg, 1.0)),
            ("TitleBgActive", with_a(title, 1.0)),
            ("TitleBgCollapsed", with_a(bg, 0.8)),
            ("MenuBarBg", with_a(bg, 1.0)),
            ("ScrollbarBg", with_a(black, 0.2)),
            ("ScrollbarGrab", with_a(white, 0.25)),
            ("ScrollbarGrabHovered", with_a(white, 0.4)),
            ("ScrollbarGrabActive", with_a(acc, 1.0)),
            ("CheckMark", with_a(bright, 1.0)),
            ("SliderGrab", with_a(acc, 1.0)),
            ("SliderGrabActive", with_a(bright, 1.0)),
            ("Button", with_a(acc, 0.55)),
            ("ButtonHovered", with_a(mixc(acc, white, 0.15), 0.8)),
            ("ButtonActive", with_a(acc, 1.0)),
            ("Header", with_a(acc, 0.35)),
            ("HeaderHovered", with_a(acc, 0.55)),
            ("HeaderActive", with_a(acc, 0.75)),
            ("Separator", with_a(white, 0.14)),
            ("SeparatorHovered", with_a(acc, 0.8)),
            ("SeparatorActive", with_a(acc, 1.0)),
            ("ResizeGrip", with_a(acc, 0.25)),
            ("ResizeGripHovered", with_a(acc, 0.6)),
            ("ResizeGripActive", with_a(acc, 0.9)),
            ("Tab", with_a(acc, 0.25)),
            ("TabHovered", with_a(acc, 0.7)),
            ("TabActive", with_a(acc, 0.9)),
            ("TabSelected", with_a(acc, 0.9)),
            ("TabUnfocused", with_a(bg, 1.0)),
            ("TabUnfocusedActive", with_a(mixc(acc, black, 0.6), 1.0)),
            ("TabDimmed", with_a(bg, 1.0)),
            ("TabDimmedSelected", with_a(mixc(acc, black, 0.6), 1.0)),
            ("DockingPreview", with_a(acc, 0.5)),
            ("DockingEmptyBg", with_a(bg, 1.0)),
            ("PlotLines", with_a(bright, 1.0)),
            ("PlotLinesHovered", with_a(white, 1.0)),
            ("PlotHistogram", with_a(acc, 1.0)),
            ("PlotHistogramHovered", with_a(bright, 1.0)),
            ("TextSelectedBg", with_a(acc, 0.4)),
            ("DragDropTarget", with_a(bright, 1.0)),
            ("NavHighlight", with_a(acc, 1.0)),
        ]);
    } else {
        let bg = mixc(acc, white, 0.94);
        let title = mixc(acc, white, 0.88);
        let text = [0.08, 0.12, 0.22];
        let soft = |t: f32| mixc(acc, white, t);
        colors.extend_from_slice(&[
            ("Text", with_a(text, 1.0)),
            ("TextDisabled", with_a(text, 0.45)),
            ("WindowBg", with_a(bg, 0.98)),
            ("ChildBg", with_a(bg, 0.0)),
            ("PopupBg", with_a(bg, 0.99)),
            ("Border", with_a(black, 0.12)),
            ("BorderShadow", with_a(black, 0.0)),
            ("FrameBg", with_a(white, 0.75)),
            ("FrameBgHovered", with_a(white, 0.95)),
            ("FrameBgActive", with_a(white, 1.0)),
            ("TitleBg", with_a(title, 1.0)),
            ("TitleBgActive", with_a(soft(0.8), 1.0)),
            ("TitleBgCollapsed", with_a(title, 0.8)),
            ("MenuBarBg", with_a(title, 1.0)),
            ("ScrollbarBg", with_a(black, 0.04)),
            ("ScrollbarGrab", with_a(black, 0.2)),
            ("ScrollbarGrabHovered", with_a(black, 0.32)),
            ("ScrollbarGrabActive", with_a(acc, 1.0)),
            ("CheckMark", with_a(acc, 1.0)),
            ("SliderGrab", with_a(acc, 1.0)),
            ("SliderGrabActive", with_a(mixc(acc, black, 0.15), 1.0)),
            ("Button", with_a(soft(0.75), 1.0)),
            ("ButtonHovered", with_a(soft(0.6), 1.0)),
            ("ButtonActive", with_a(soft(0.45), 1.0)),
            ("Header", with_a(soft(0.75), 1.0)),
            ("HeaderHovered", with_a(soft(0.62), 1.0)),
            ("HeaderActive", with_a(soft(0.5), 1.0)),
            ("Separator", with_a(black, 0.12)),
            ("SeparatorHovered", with_a(acc, 0.8)),
            ("SeparatorActive", with_a(acc, 1.0)),
            ("ResizeGrip", with_a(acc, 0.25)),
            ("ResizeGripHovered", with_a(acc, 0.6)),
            ("ResizeGripActive", with_a(acc, 0.9)),
            ("Tab", with_a(soft(0.8), 1.0)),
            ("TabHovered", with_a(soft(0.6), 1.0)),
            ("TabActive", with_a(soft(0.5), 1.0)),
            ("TabSelected", with_a(soft(0.5), 1.0)),
            ("TabUnfocused", with_a(title, 1.0)),
            ("TabUnfocusedActive", with_a(soft(0.7), 1.0)),
            ("TabDimmed", with_a(title, 1.0)),
            ("TabDimmedSelected", with_a(soft(0.7), 1.0)),
            ("DockingPreview", with_a(acc, 0.5)),
            ("DockingEmptyBg", with_a(bg, 1.0)),
            ("PlotLines", with_a(acc, 1.0)),
            ("PlotLinesHovered", with_a(mixc(acc, black, 0.3), 1.0)),
            ("PlotHistogram", with_a(acc, 1.0)),
            ("PlotHistogramHovered", with_a(mixc(acc, black, 0.2), 1.0)),
            ("TextSelectedBg", with_a(acc, 0.35)),
            ("DragDropTarget", with_a(acc, 1.0)),
            ("NavHighlight", with_a(acc, 1.0)),
        ]);
    }

    let mut out: Vec<(String, String)> = vec![
        ("Alpha".into(), "0.970000".into()),
        ("WindowRounding".into(), "18.000000".into()),
        ("ChildRounding".into(), "14.000000".into()),
        ("FrameRounding".into(), "12.000000".into()),
        ("PopupRounding".into(), "14.000000".into()),
        ("ScrollbarRounding".into(), "12.000000".into()),
        ("GrabRounding".into(), "12.000000".into()),
        ("TabRounding".into(), "12.000000".into()),
        ("StyleIndex".into(), "4".into()), // Custom Advanced: ReShade reads the colour keys below
        ("ColFPSText".into(), fmt_rgba(with_a(mixc(acc, white, if dark { 0.25 } else { 0.0 }), 1.0))),
    ];
    for (k, v) in colors {
        out.push((k.to_string(), fmt_rgba(v)));
    }
    out
}

/// Edits only the [STYLE] section of ReShade.ini. Other settings and presets are left alone.
/// True when the folder's dxgi.dll is the backend's own ReShade (e.g. PrismShade's loader),
/// not one HyperShade installed. Its menu and settings are then left alone.
fn has_own_reshade(dir: &Path) -> bool {
    backends::reshade_unmanaged(dir)
        || std::fs::read(dir.join("dxgi.dll")).map(|b| !reshade_update::is_known_reshade(&b)).unwrap_or(false)
}

fn apply_menu_style(dir: &Path, dark: bool, accent: usize) -> Result<(), String> {
    if has_own_reshade(dir) {
        return Ok(());
    }
    let path = dir.join("ReShade.ini");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("could not read ReShade.ini: {e}"))?;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();

    let header = match lines.iter().position(|l| l.trim().eq_ignore_ascii_case("[STYLE]")) {
        Some(h) => h,
        None => {
            if lines.last().map(|l| !l.is_empty()).unwrap_or(false) {
                lines.push(String::new());
            }
            lines.push("[STYLE]".to_string());
            lines.len() - 1
        }
    };
    for (key, value) in menu_style_entries(dark, accent) {
        let end = lines[header + 1..]
            .iter()
            .position(|l| l.trim_start().starts_with('['))
            .map(|p| header + 1 + p)
            .unwrap_or(lines.len());
        let prefix = format!("{key}=");
        let new_line = format!("{key}={value}");
        match lines[header + 1..end].iter().position(|l| l.starts_with(&prefix)) {
            Some(p) => lines[header + 1 + p] = new_line,
            None => lines.insert(header + 1, new_line),
        }
    }
    let mut out = lines.join(eol);
    out.push_str(eol);
    std::fs::write(&path, out).map_err(|e| format!("could not write ReShade.ini: {e}"))
}

/// Re-applies the HyperShade menu style. Runs at startup, on every launch and when the theme
/// changes, so edits made in ReShade's own style settings are reset.
fn enforce_menu_style(s: &Settings) {
    let dir = reshade_target(s).and_then(|t| Path::new(&t).parent().map(|p| p.to_path_buf()));
    if let Some(d) = dir {
        if d.join("ReShade.ini").is_file() {
            let _ = apply_menu_style(&d, s.dark_mode, s.accent as usize);
            let _ = apply_performance(&d, s.lean_reshade, s.show_fps, s.menu_key);
        }
    }
}

// ============================================================ menu key

const DEFAULT_MENU_KEY: [u32; 4] = [0x24, 0, 0, 0]; // Home, ReShade's default

/// LunarShade's menu always opens with Home, so its key can't be changed. Other backends (MV, ...)
/// use the key picked in Settings.
fn menu_key_locked(dir: &Path) -> bool {
    let named_lunar = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase().starts_with("lunarshade"))
        .unwrap_or(false);
    named_lunar || dir.join("LunarShade.exe").is_file()
}

fn menu_key_locked_for(s: &Settings) -> bool {
    reshade_dir(s).map(|d| menu_key_locked(&d)).unwrap_or(false)
}

/// The menu key in effect: Home for LunarShade, else HyperShade's setting, else what
/// ReShade.ini says, else Home.
fn current_menu_key(s: &Settings) -> [u32; 4] {
    if menu_key_locked_for(s) {
        return DEFAULT_MENU_KEY;
    }
    if let Some(k) = s.menu_key {
        return k;
    }
    reshade_dir(s)
        .and_then(|d| std::fs::read_to_string(d.join("ReShade.ini")).ok())
        .and_then(|text| {
            let mut in_input = false;
            for line in text.lines() {
                let t = line.trim_start_matches('\u{feff}').trim();
                if t.starts_with('[') {
                    in_input = t.eq_ignore_ascii_case("[INPUT]");
                } else if in_input {
                    if let Some(v) = t.strip_prefix("KeyOverlay=") {
                        let n: Vec<u32> = v.split(',').filter_map(|p| p.trim().parse().ok()).collect();
                        if n.len() >= 4 && n[0] != 0 {
                            return Some([n[0], n[1], n[2], n[3]]);
                        }
                    }
                }
            }
            None
        })
        .unwrap_or(DEFAULT_MENU_KEY)
}

/// Windows virtual-key code for a key press as Slint reports it (its `event.text`).
fn slint_key_to_vk(text: &str) -> Option<u32> {
    use slint::platform::Key;
    let specials: [(Key, u32); 22] = [
        (Key::Backspace, 0x08), (Key::Tab, 0x09), (Key::Return, 0x0D), (Key::Pause, 0x13),
        (Key::CapsLock, 0x14), (Key::Space, 0x20), (Key::PageUp, 0x21), (Key::PageDown, 0x22),
        (Key::End, 0x23), (Key::Home, 0x24), (Key::LeftArrow, 0x25), (Key::UpArrow, 0x26),
        (Key::RightArrow, 0x27), (Key::DownArrow, 0x28), (Key::Insert, 0x2D), (Key::Delete, 0x2E),
        (Key::Menu, 0x5D), (Key::ScrollLock, 0x91), (Key::SysReq, 0x2C), (Key::Backtab, 0x09),
        (Key::Stop, 0x13), (Key::Escape, 0x1B),
    ];
    for (k, vk) in specials {
        if SharedString::from(k).as_str() == text {
            return Some(vk);
        }
    }
    let fkeys = [
        Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10, Key::F11, Key::F12,
        Key::F13, Key::F14, Key::F15, Key::F16, Key::F17, Key::F18, Key::F19, Key::F20, Key::F21, Key::F22, Key::F23, Key::F24,
    ];
    for (i, k) in fkeys.into_iter().enumerate() {
        if SharedString::from(k).as_str() == text {
            return Some(0x70 + i as u32);
        }
    }
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    match c {
        'a'..='z' => Some(c as u32 - 'a' as u32 + 0x41),
        'A'..='Z' => Some(c as u32),
        // Ctrl+letter can arrive as a control character.
        '\u{1}'..='\u{1a}' => Some(c as u32 - 1 + 0x41),
        '0'..='9' => Some(c as u32),
        ')' => Some(0x30),
        '!' => Some(0x31),
        '@' => Some(0x32),
        '#' => Some(0x33),
        '$' => Some(0x34),
        '%' => Some(0x35),
        '^' => Some(0x36),
        '&' => Some(0x37),
        '*' => Some(0x38),
        '(' => Some(0x39),
        ';' | ':' => Some(0xBA),
        '=' | '+' => Some(0xBB),
        ',' | '<' => Some(0xBC),
        '-' | '_' => Some(0xBD),
        '.' | '>' => Some(0xBE),
        '/' | '?' => Some(0xBF),
        '`' | '~' => Some(0xC0),
        '[' | '{' => Some(0xDB),
        '\\' | '|' => Some(0xDC),
        ']' | '}' => Some(0xDD),
        '\'' | '"' => Some(0xDE),
        _ => None,
    }
}

fn vk_name(vk: u32) -> String {
    match vk {
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x13 => "Pause".into(),
        0x14 => "Caps Lock".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "Page Up".into(),
        0x22 => "Page Down".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2C => "Print Screen".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).map(|c| c.to_string()).unwrap_or_default(),
        0x5D => "Menu".into(),
        0x60..=0x69 => format!("Num {}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x90 => "Num Lock".into(),
        0x91 => "Scroll Lock".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => format!("Key {vk}"),
    }
}

fn menu_key_label(k: [u32; 4]) -> String {
    let mut parts = Vec::new();
    if k[1] != 0 {
        parts.push("Ctrl".to_string());
    }
    if k[2] != 0 {
        parts.push("Shift".to_string());
    }
    if k[3] != 0 {
        parts.push("Alt".to_string());
    }
    parts.push(vk_name(k[0]));
    parts.join(" + ")
}

// ============================================================ performance

fn reshade_dir(s: &Settings) -> Option<PathBuf> {
    reshade_target(s).and_then(|t| Path::new(&t).parent().map(|p| p.to_path_buf()))
}

/// Sets `key=value` inside `[section]` of an ini given as lines, creating the section if needed.
fn ini_set(lines: &mut Vec<String>, section: &str, key: &str, value: &str) {
    let header_text = format!("[{section}]");
    let header = match lines.iter().position(|l| l.trim_start_matches('\u{feff}').trim().eq_ignore_ascii_case(&header_text)) {
        Some(h) => h,
        None => {
            if lines.last().map(|l| !l.is_empty()).unwrap_or(false) {
                lines.push(String::new());
            }
            lines.push(header_text);
            lines.len() - 1
        }
    };
    let end = lines[header + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map(|p| header + 1 + p)
        .unwrap_or(lines.len());
    let prefix = format!("{key}=");
    let new_line = format!("{key}={value}");
    match lines[header + 1..end].iter().position(|l| l.starts_with(&prefix)) {
        Some(p) => lines[header + 1 + p] = new_line,
        None => lines.insert(header + 1, new_line),
    }
}

/// Lean mode: only effects that are switched on get loaded. The FPS counter is shown whenever
/// `show_fps` is on (ShowFPS=1 = always visible, even with the menu closed).
/// Edits only these keys in ReShade.ini; everything else stays as it was.
fn apply_performance(dir: &Path, lean: bool, show_fps: bool, menu_key: Option<[u32; 4]>) -> Result<(), String> {
    if has_own_reshade(dir) {
        return Ok(());
    }
    let path = dir.join("ReShade.ini");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("could not read ReShade.ini: {e}"))?;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    ini_set(&mut lines, "GENERAL", "SkipLoadingDisabledEffects", if lean { "1" } else { "0" });
    ini_set(&mut lines, "OVERLAY", "ShowFPS", if show_fps { "1" } else { "0" });
    let menu_key = if menu_key_locked(dir) { Some(DEFAULT_MENU_KEY) } else { menu_key };
    if let Some([vk, ctrl, shift, alt]) = menu_key {
        ini_set(&mut lines, "INPUT", "KeyOverlay", &format!("{vk},{ctrl},{shift},{alt}"));
    }
    let mut out = lines.join(eol);
    out.push_str(eol);
    std::fs::write(&path, out).map_err(|e| format!("could not write ReShade.ini: {e}"))
}

/// Turns every installed effect off by renaming its .fx to .fx.off. ReShade then loads none of them.
fn disable_all_effects(ui: &MainWindow, shared: &Shared) {
    let s = shared.lock().unwrap().clone();
    let Some(fx) = effects_dir(&s) else {
        toast(ui, "Install ReShade first (ReShade setup page)");
        return;
    };
    let packs = LIBRARY.lock().unwrap().clone().unwrap_or_default();
    let mut count = 0usize;
    for pack in &packs {
        let dest = pack_dest(&fx, &pack.id);
        for (rel, _) in &pack.effects {
            let on = dest.join(rel);
            if on.is_file() && std::fs::rename(&on, dest.join(format!("{rel}.off"))).is_ok() {
                count += 1;
            }
        }
    }
    refresh(ui, &s);
    toast(ui, &format!("{count} effects turned off. Restart the game to apply."));
}

/// Pauses or resumes ReShade by renaming its DLL. Lets you compare FPS with and without it.
fn set_reshade_enabled(ui: &MainWindow, shared: &Shared, enable: bool) {
    let s = shared.lock().unwrap().clone();
    let Some(dir) = reshade_dir(&s) else { return };
    let on = dir.join("dxgi.dll");
    let off = dir.join("dxgi.dll.off");
    let result = if enable && off.is_file() {
        std::fs::rename(&off, &on)
    } else if !enable && on.is_file() {
        std::fs::rename(&on, &off)
    } else {
        Ok(())
    };
    match result {
        Ok(()) => {
            refresh(ui, &s);
            toast(ui, if enable { "ReShade on. Restart the game to apply." } else { "ReShade paused. Restart the game to apply." });
        }
        Err(e) => toast(ui, &format!("Could not switch ReShade: {e}")),
    }
}
