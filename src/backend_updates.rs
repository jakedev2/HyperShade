//! Backends that HyperShade keeps up to date by itself, from their official GitHub releases.
//! Each version is installed as its own folder, e.g. `Backends\LunarShade v1.1`, and older
//! versions that HyperShade installed are removed once the new one is in place.
use crate::settings::data_dir;
use crate::sys;
use std::path::PathBuf;

/// A file inside each folder HyperShade installed; holds the source repo.
const MARKER: &str = ".hypershade-managed";

pub struct Source {
    /// Shown in the dropdown before the version: "LunarShade" -> "LunarShade v1.1"
    pub name: &'static str,
    pub repo: &'static str,
    /// Exe file name the release must contain (case-insensitive)
    pub exe: &'static str,
}

pub const SOURCES: &[Source] = &[Source { name: "LunarShade", repo: "Rileycailean/LunarShade", exe: "LunarShade.exe" }];

/// Folders installed by HyperShade before managed backends existed; replaced by the managed one.
const LEGACY: &[&str] = &["LunarShade 1.1"];

fn backends_dir() -> PathBuf {
    data_dir().join("Backends")
}

/// "Release-V1.1" / "v1.1" / "1.1.0" -> "1.1". None when the tag has no number.
fn version_from_tag(tag: &str) -> Option<String> {
    let start = tag.find(|c: char| c.is_ascii_digit())?;
    let v: String = tag[start..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let v = v.trim_end_matches('.').to_string();
    (!v.is_empty()).then_some(v)
}

/// Installs the latest release of `src` if it is not there yet.
/// Returns the backend's dropdown name when a new version was installed.
pub fn sync(src: &Source) -> Result<Option<String>, String> {
    let body = sys::http_get_text(&format!("https://api.github.com/repos/{}/releases/latest", src.repo))?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or_default();
    let version = version_from_tag(tag)
        .or_else(|| version_from_tag(v["name"].as_str().unwrap_or_default()))
        .ok_or_else(|| format!("{}: latest release has no version number", src.name))?;
    let url = v["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str().unwrap_or_default().eq_ignore_ascii_case(src.exe)))
        .and_then(|x| x["browser_download_url"].as_str())
        .ok_or_else(|| format!("{}: latest release has no {}", src.name, src.exe))?
        .to_string();

    let name = format!("{} v{}", src.name, version);
    let root = backends_dir();
    let dir = root.join(&name);
    let exe = dir.join(src.exe);
    if exe.is_file() {
        remove_old(src, &name);
        return Ok(None);
    }

    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let part = dir.join(format!("{}.part", src.exe));
    let _ = std::fs::remove_file(&part);
    if let Err(e) = sys::download(&url, &part) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("{}: download failed: {e}", src.name));
    }
    std::fs::rename(&part, &exe).map_err(|e| e.to_string())?;
    let _ = std::fs::write(dir.join(MARKER), src.repo);
    // Bring over ReShade, its settings and effects from the version being replaced.
    for old in old_versions(src, &name) {
        copy_missing(&old, &dir, src.exe);
    }
    sys::log(&format!("Installed backend {name} from github.com/{}", src.repo));
    remove_old(src, &name);
    Ok(Some(name))
}

/// Other versions of `src` that HyperShade installed (plus the legacy bundled folder).
fn old_versions(src: &Source, keep: &str) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(backends_dir()) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.path().is_dir())
        .filter(|e| {
            let fname = e.file_name().to_string_lossy().into_owned();
            if fname.eq_ignore_ascii_case(keep) {
                return false;
            }
            let managed = std::fs::read_to_string(e.path().join(MARKER)).map(|r| r.trim() == src.repo).unwrap_or(false);
            managed || LEGACY.iter().any(|l| l.eq_ignore_ascii_case(&fname))
        })
        .map(|e| e.path())
        .collect()
}

/// Deletes the old versions (skips any that are in use).
fn remove_old(src: &Source, keep: &str) {
    for p in old_versions(src, keep) {
        // Rename first: Windows refuses while a file inside is in use, so a running
        // backend is never left half-deleted. It is tried again on the next check.
        let trash_root = data_dir().join("Updates").join("old-backends");
        let _ = std::fs::create_dir_all(&trash_root);
        let trash = trash_root.join(p.file_name().unwrap_or_default());
        let _ = std::fs::remove_dir_all(&trash);
        if std::fs::rename(&p, &trash).is_ok() && std::fs::remove_dir_all(&trash).is_ok() {
            sys::log(&format!("Removed old backend {}", p.display()));
        }
    }
}

/// Copies everything from `from` into `to` that `to` does not have yet, except the backend exe.
fn copy_missing(from: &std::path::Path, to: &std::path::Path, exe: &str) {
    let Ok(rd) = std::fs::read_dir(from) else { return };
    for e in rd.flatten() {
        let name = e.file_name();
        let n = name.to_string_lossy();
        if n.eq_ignore_ascii_case(exe) || n == MARKER || n.ends_with(".part") {
            continue;
        }
        let (src, dst) = (e.path(), to.join(&name));
        if src.is_dir() {
            let _ = std::fs::create_dir_all(&dst);
            copy_missing(&src, &dst, "");
        } else if !dst.exists() {
            let _ = std::fs::copy(&src, &dst);
        }
    }
}

// ------------------------------------------------------------------ MV (from zip files)
//
// MV is shared as zips on Discord, named like "MV 2.7.1 version-a6be0dc9d0dd480e.zip"
// (Discord may save it as "MV_2.7.1_version-….zip"). HyperShade installs one when the user
// picks it, or when a newer one lands in their Downloads folder.

const MV_MARKER_SOURCE: &str = "mv-zip";

/// "MV 2.7.1 version-….zip" -> "2.7.1"
pub fn mv_version_from_file(file_name: &str) -> Option<String> {
    let lower = file_name.to_lowercase();
    if !lower.ends_with(".zip") || !lower.starts_with("mv") {
        return None;
    }
    let rest = lower[2..].trim_start_matches([' ', '_', '-', '.']);
    let v: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let v = v.trim_end_matches('.').to_string();
    (v.contains('.') && v.chars().next().is_some_and(|c| c.is_ascii_digit())).then_some(v)
}

/// Installed MV folders: (version, path)
fn mv_installed() -> Vec<(String, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(backends_dir()) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let v = n.strip_prefix("MV ").or_else(|| n.strip_prefix("mv "))?;
            v.chars().next().filter(|c| c.is_ascii_digit())?;
            Some((v.trim_start_matches(['v', 'V']).to_string(), e.path()))
        })
        .collect()
}

/// "… version-a6be0dc9d0dd480e.zip" -> "version-a6be0dc9d0dd480e" (the Roblox build it is for)
pub fn mv_roblox_build(file_name: &str) -> Option<String> {
    let lower = file_name.to_lowercase();
    let i = lower.find("version-")?;
    let id: String = lower[i + 8..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    (!id.is_empty()).then(|| format!("version-{id}"))
}

/// The installed MV's Roblox build and when it was installed (from its marker file).
fn mv_installed_build() -> Option<(String, std::time::SystemTime)> {
    let cur = mv_current_version()?;
    let marker = backends_dir().join(format!("MV {cur}")).join(MARKER);
    let text = std::fs::read_to_string(&marker).ok()?;
    let build = text.lines().nth(1).unwrap_or_default().trim().to_string();
    let when = std::fs::metadata(&marker).and_then(|m| m.modified()).ok()?;
    Some((build, when))
}

/// Newest installed MV version, if any.
pub fn mv_current_version() -> Option<String> {
    let mut best: Option<String> = None;
    for (v, _) in mv_installed() {
        if best.as_deref().map(|b| crate::updater::is_newer(&v, b)).unwrap_or(true) {
            best = Some(v);
        }
    }
    best
}

pub enum MvResult {
    Installed(String),
    AlreadyCurrent(String),
}

/// Installs an MV zip as `Backends\MV <version>`, carrying over ReShade files from the
/// previous MV and removing it. With `only_newer`, older or equal versions are skipped.
pub fn install_mv_zip(zip: &std::path::Path, only_newer: bool) -> Result<MvResult, String> {
    let file = zip.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let version = mv_version_from_file(&file)
        .ok_or_else(|| format!("\"{file}\" doesn't look like an MV zip (expected a name like \"MV 2.7.1 ….zip\")"))?;
    let name = format!("MV {version}");
    let build = mv_roblox_build(&file).unwrap_or_default();
    if let Some(cur) = mv_current_version() {
        // Same MV number rebuilt for a new Roblox version counts as an update.
        let rebuilt = cur == version && mv_installed_build().map(|(b, _)| b != build).unwrap_or(false);
        if only_newer && !crate::updater::is_newer(&version, &cur) && !rebuilt {
            return Ok(MvResult::AlreadyCurrent(format!("MV {cur}")));
        }
    }

    // Extract to a scratch folder first, so a bad zip never touches the backend list.
    let scratch = data_dir().join("Updates").join(format!("extract-{name}"));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    if let Err(e) = sys::extract_zip(zip, &scratch) {
        let _ = std::fs::remove_dir_all(&scratch);
        return Err(format!("Couldn't open {file}: {e}"));
    }
    // A zip that holds one folder: use what's inside it.
    let mut content = scratch.clone();
    loop {
        let entries: Vec<_> = std::fs::read_dir(&content).map(|r| r.flatten().collect()).unwrap_or_default();
        if entries.len() == 1 && entries[0].path().is_dir() {
            content = entries[0].path();
        } else {
            break;
        }
    }
    let has_exe = std::fs::read_dir(&content)
        .map(|r| r.flatten().any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("exe"))))
        .unwrap_or(false);
    if !has_exe {
        let _ = std::fs::remove_dir_all(&scratch);
        return Err(format!("{file} has no program (.exe) in it"));
    }

    let root = backends_dir();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let dest = root.join(&name);
    if dest.exists() {
        let trash = data_dir().join("Updates").join("old-backends").join(format!("{name}-replaced"));
        let _ = std::fs::create_dir_all(trash.parent().unwrap());
        let _ = std::fs::remove_dir_all(&trash);
        std::fs::rename(&dest, &trash).map_err(|_| format!("{name} is in use - close it and try again"))?;
        copy_missing(&trash, &content, "");
        let _ = std::fs::remove_dir_all(&trash);
    }
    std::fs::rename(&content, &dest).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&scratch);
    let _ = std::fs::write(dest.join(MARKER), format!("{MV_MARKER_SOURCE}\n{build}\n"));

    // Carry over ReShade + effects from the previous MV, then remove it.
    for (v, p) in mv_installed() {
        if v == version {
            continue;
        }
        let exe_names: Vec<String> = std::fs::read_dir(&p)
            .map(|r| {
                r.flatten()
                    .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        copy_missing_except(&p, &dest, &exe_names);
        let trash = data_dir().join("Updates").join("old-backends").join(p.file_name().unwrap_or_default());
        let _ = std::fs::create_dir_all(trash.parent().unwrap());
        let _ = std::fs::remove_dir_all(&trash);
        if std::fs::rename(&p, &trash).is_ok() && std::fs::remove_dir_all(&trash).is_ok() {
            sys::log(&format!("Removed old backend MV {v}"));
        }
    }
    sys::log(&format!("Installed backend {name} from {}", zip.display()));
    Ok(MvResult::Installed(name))
}

/// Like `copy_missing`, but skips the old version's programs (the new zip has its own).
fn copy_missing_except(from: &std::path::Path, to: &std::path::Path, skip: &[String]) {
    let Ok(rd) = std::fs::read_dir(from) else { return };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if skip.iter().any(|s| s.eq_ignore_ascii_case(&n)) || n == MARKER {
            continue;
        }
        let (src, dst) = (e.path(), to.join(&n));
        if src.is_dir() {
            let _ = std::fs::create_dir_all(&dst);
            copy_missing(&src, &dst, "");
        } else if !dst.exists() {
            let _ = std::fs::copy(&src, &dst);
        }
    }
}

/// The user's Downloads folder.
pub fn downloads_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Downloads")).filter(|p| p.is_dir())
}

/// The newest MV zip in Downloads that is newer than the installed MV, if any.
/// Files modified in the last few seconds are skipped (they may still be downloading).
pub fn mv_zip_in_downloads() -> Option<PathBuf> {
    let dir = downloads_dir()?;
    let current = mv_current_version();
    let installed = mv_installed_build();
    let mut best: Option<(String, PathBuf, std::time::SystemTime)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(v) = mv_version_from_file(&name) else { continue };
        let fresh = e
            .metadata()
            .and_then(|m| m.modified())
            .map(|t| t.elapsed().map(|d| d.as_secs() < 3).unwrap_or(true))
            .unwrap_or(true);
        if fresh {
            continue;
        }
        let modified = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        let newer = current.as_deref().map(|c| crate::updater::is_newer(&v, c)).unwrap_or(true);
        // same MV number, other Roblox build, downloaded after the installed one
        let rebuilt = current.as_deref() == Some(v.as_str())
            && installed
                .as_ref()
                .is_some_and(|(b, when)| mv_roblox_build(&name).is_some_and(|nb| &nb != b) && modified > *when);
        if !newer && !rebuilt {
            continue;
        }
        let better = match &best {
            None => true,
            Some((bv, _, bt)) => crate::updater::is_newer(&v, bv) || (&v == bv && modified > *bt),
        };
        if better {
            best = Some((v, e.path(), modified));
        }
    }
    best.map(|(_, p, _)| p)
}

/// Syncs every managed backend. Returns the names newly installed.
pub fn sync_all() -> Vec<String> {
    let mut out = Vec::new();
    for s in SOURCES {
        match sync(s) {
            Ok(Some(n)) => out.push(n),
            Ok(None) => {}
            Err(e) => sys::log(&format!("Backend update check failed: {e}")),
        }
    }
    out
}
