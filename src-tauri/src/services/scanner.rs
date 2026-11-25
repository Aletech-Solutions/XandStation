use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use walkdir::WalkDir;

use crate::domain::emulator::{EmulatorScanResult, ExecutableScanResult, RomScanResult};
use crate::services::emulator_definitions::Registry;

// ---------------------------------------------------------------------------
// ROM scanner
// ---------------------------------------------------------------------------

/// Recursively walk `folder` and return every file whose extension matches
/// a platform's known extensions. Titles are the filename stem sanitised of
/// common region/revision tags (e.g. "(USA)", "[!]", "Rev 1").
///
/// Files for known playlist formats (`.cue`, `.m3u`, `.gdi`) are preferred:
/// if a `.cue` file is present we include it instead of the raw `.bin` files
/// it references, mirroring Playnite's playlist pre-pass.
///
/// For PS3 (`platform_id == "ps3"`), an additional pass scans for folder-based
/// games by looking for `EBOOT.BIN` files and reading metadata from `PARAM.SFO`.
pub fn scan_roms(folder: &Path, platform_id: &str, registry: &Arc<Registry>) -> Vec<RomScanResult> {
    let platform = match registry.platform(platform_id) {
        Some(p) => p,
        None => return vec![],
    };
    let ext_set: HashSet<String> = platform.extensions.iter().map(|e| e.to_lowercase()).collect();

    let playlist_exts: HashSet<&str> = ["cue", "m3u", "gdi"].iter().copied().collect();

    let mut results: Vec<RomScanResult> = Vec::new();
    let mut playlist_dirs: HashSet<PathBuf> = HashSet::new();

    // PS3 folder-based games: scan for EBOOT.BIN / ISO.BIN.EDAT before
    // the normal extension-based pass so we pick up extracted disc games.
    if platform_id == "ps3" {
        let mut seen_eboot_dirs: HashSet<PathBuf> = HashSet::new();
        for entry in WalkDir::new(folder).max_depth(10).into_iter().flatten() {
            if !entry.file_type().is_file() { continue; }
            let path = entry.path();
            let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let is_eboot = file_name.eq_ignore_ascii_case("EBOOT.BIN");
            let is_iso_edat = file_name.eq_ignore_ascii_case("ISO.BIN.EDAT");
            if !is_eboot && !is_iso_edat { continue; }

            // Deduplicate: only one entry per containing game directory.
            if let Some(parent) = path.parent() {
                if !seen_eboot_dirs.insert(parent.to_path_buf()) {
                    continue;
                }
            }

            // Try to find PARAM.SFO relative to this file.
            // Standard layout: .../USRDIR/EBOOT.BIN → .../PARAM.SFO
            // Also check parent dir directly for ISO.BIN.EDAT.
            let title = resolve_ps3_title(path);

            results.push(RomScanResult {
                path: path.to_string_lossy().to_string(),
                title,
                platform_id: platform_id.to_string(),
                extension: String::new(),
            });
        }
    }

    // First pass: collect playlist entries and mark their directories.
    for entry in WalkDir::new(folder).max_depth(10).into_iter().flatten() {
        if !entry.file_type().is_file() { continue; }
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if playlist_exts.contains(ext.as_str()) && ext_set.contains(&ext) {
            if let Some(dir) = path.parent() {
                playlist_dirs.insert(dir.to_path_buf());
            }
            results.push(rom_result(path, platform_id, &ext));
        }
    }

    // Second pass: collect non-playlist files, skipping directories that
    // already have a playlist file (avoids importing raw .bin alongside .cue).
    for entry in WalkDir::new(folder).max_depth(10).into_iter().flatten() {
        if !entry.file_type().is_file() { continue; }
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if playlist_exts.contains(ext.as_str()) { continue; }
        if !ext_set.contains(&ext) { continue; }
        let parent = path.parent().unwrap_or(folder);
        if playlist_dirs.contains(parent) { continue; }
        results.push(rom_result(path, platform_id, &ext));
    }

    results.sort_by(|a, b| a.title.cmp(&b.title));
    results
}

/// Resolve the game title for a PS3 EBOOT.BIN or ISO.BIN.EDAT.
/// Searches for PARAM.SFO in nearby directories matching the standard
/// PS3 folder layout, then parses it to extract the TITLE field.
fn resolve_ps3_title(eboot_path: &Path) -> String {
    // Standard: .../USRDIR/EBOOT.BIN → PARAM.SFO is at .../PARAM.SFO
    // Also: .../PS3_GAME/USRDIR/EBOOT.BIN → .../PS3_GAME/PARAM.SFO
    let search_dirs: Vec<PathBuf> = {
        let mut dirs = Vec::new();
        // Parent of EBOOT.BIN (the USRDIR)
        if let Some(usrdir) = eboot_path.parent() {
            // One level up from USRDIR — the game root or PS3_GAME dir
            if let Some(game_dir) = usrdir.parent() {
                dirs.push(game_dir.to_path_buf());
                // One more level up (if inside PS3_GAME)
                if let Some(outer) = game_dir.parent() {
                    dirs.push(outer.to_path_buf());
                }
            }
            dirs.push(usrdir.to_path_buf());
        }
        dirs
    };

    for dir in &search_dirs {
        let sfo_path = dir.join("PARAM.SFO");
        if sfo_path.is_file() {
            if let Some(title) = parse_param_sfo_title(&sfo_path) {
                let trimmed = title.trim().to_string();
                if !trimmed.is_empty() {
                    return trimmed;
                }
            }
        }
    }

    // Fallback: use the grandparent directory name as the title.
    eboot_path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(|s| sanitize_title(s))
        .unwrap_or_else(|| "Unknown PS3 Game".to_string())
}

/// Parse a PS3 PARAM.SFO binary file and extract the value of a given key.
/// SFO format: https://psdevwiki.com/ps3/PARAM.SFO
fn parse_param_sfo_title(path: &Path) -> Option<String> {
    let data = std::fs::read(path).ok()?;
    parse_sfo_value(&data, "TITLE")
}

fn parse_sfo_value(data: &[u8], target_key: &str) -> Option<String> {
    if data.len() < 0x14 { return None; }

    // Validate magic: 0x00 PSF
    if data.get(0..4)? != b"\x00PSF" { return None; }

    let key_table_offset = u32::from_le_bytes(data[0x08..0x0C].try_into().ok()?) as usize;
    let data_table_offset = u32::from_le_bytes(data[0x0C..0x10].try_into().ok()?) as usize;
    let entries_count = u32::from_le_bytes(data[0x10..0x14].try_into().ok()?) as usize;

    let index_start = 0x14;
    let index_entry_size = 0x10;

    for i in 0..entries_count {
        let entry_offset = index_start + i * index_entry_size;
        if entry_offset + index_entry_size > data.len() { break; }

        let rel_key_offset = u16::from_le_bytes(
            data[entry_offset..entry_offset + 2].try_into().ok()?,
        ) as usize;
        let data_fmt = u16::from_le_bytes(
            data[entry_offset + 2..entry_offset + 4].try_into().ok()?,
        );
        let data_len = u32::from_le_bytes(
            data[entry_offset + 4..entry_offset + 8].try_into().ok()?,
        ) as usize;
        let rel_data_offset = u32::from_le_bytes(
            data[entry_offset + 0x0C..entry_offset + 0x10].try_into().ok()?,
        ) as usize;

        let abs_key = key_table_offset + rel_key_offset;
        if abs_key >= data.len() { continue; }

        // Read null-terminated key string.
        let key_end = data[abs_key..]
            .iter()
            .position(|&b| b == 0)
            .map(|p| abs_key + p)
            .unwrap_or(data.len());
        let key = std::str::from_utf8(&data[abs_key..key_end]).ok()?;

        if key != target_key { continue; }

        let abs_data = data_table_offset + rel_data_offset;
        if abs_data >= data.len() { continue; }
        let end = (abs_data + data_len).min(data.len());

        // data_fmt 0x0204 = UTF-8 string, 0x0404 = uint32
        if data_fmt == 0x0404 && data_len >= 4 {
            let val = u32::from_le_bytes(
                data[abs_data..abs_data + 4].try_into().ok()?,
            );
            return Some(val.to_string());
        }

        // UTF-8 string (null-terminated)
        let raw = &data[abs_data..end];
        let trimmed = raw.split(|&b| b == 0).next().unwrap_or(raw);
        return String::from_utf8(trimmed.to_vec()).ok();
    }

    None
}

fn rom_result(path: &Path, platform_id: &str, ext: &str) -> RomScanResult {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    RomScanResult {
        path: path.to_string_lossy().to_string(),
        title: sanitize_title(stem),
        platform_id: platform_id.to_string(),
        extension: ext.to_string(),
    }
}

/// Strip common ROM tags from a filename stem.
fn sanitize_title(stem: &str) -> String {
    let re_parens = regex::Regex::new(r"\s*[\(\[][^\)\]]*[\)\]]").unwrap();
    let cleaned = re_parens.replace_all(stem, "");
    let re_spaces = regex::Regex::new(r"\s{2,}").unwrap();
    re_spaces.replace_all(cleaned.trim(), " ").to_string()
}

// ---------------------------------------------------------------------------
// Emulator auto-detector
// ---------------------------------------------------------------------------

/// Search a set of root directories for installed emulators matching the
/// bundled definitions. Returns one result per (install_dir, profile) pair
/// that is confirmed present on disk.
pub fn scan_for_emulators(roots: &[PathBuf], registry: &Arc<Registry>) -> Vec<EmulatorScanResult> {
    let search_roots = default_search_roots(roots);
    let mut found: Vec<EmulatorScanResult> = Vec::new();

    for def in registry.all_definitions() {
        for root in &search_roots {
            // Walk up to 3 levels under each root so we catch installs like
            // "Program Files/Emulators/PCSX2/pcsx2-qt.exe".
            for entry in WalkDir::new(root).max_depth(3).into_iter().flatten() {
                if !entry.file_type().is_dir() { continue; }
                let dir = entry.path();
                for profile in &def.profiles {
                    if let Some(exe_path) = registry.resolve_exe(&def.id, &profile.id, dir) {
                        // Avoid duplicates for the same (definition, install_dir).
                        let already = found.iter().any(|r| {
                            r.definition_id == def.id
                                && r.profile_id == profile.id
                                && r.install_dir == dir.to_string_lossy()
                        });
                        if already { continue; }
                        found.push(EmulatorScanResult {
                            definition_id: def.id.clone(),
                            profile_id: profile.id.clone(),
                            install_dir: dir.to_string_lossy().to_string(),
                            executable_path: exe_path.to_string_lossy().to_string(),
                            emulator_name: def.name.clone(),
                            profile_name: profile.name.clone(),
                        });
                    }
                }
            }
        }
    }

    found
}

/// Merge the user-supplied extra roots with the OS default search paths
/// (Program Files / Steam library folders on Windows, typical Unix paths).
fn default_search_roots(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = extra.to_vec();

    #[cfg(windows)]
    {
        for var in &["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
            if let Ok(p) = std::env::var(var) {
                let path = PathBuf::from(p);
                if path.is_dir() { roots.push(path); }
            }
        }
        // Steam default library.
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            roots.push(PathBuf::from(&local).join("Programs"));
        }
        // Common portable / retro-gaming locations.
        if let Some(home) = dirs_home() {
            roots.push(home.join("Emulators"));
            roots.push(home.join("Games").join("Emulators"));
        }
    }
    #[cfg(unix)]
    {
        for p in &["/usr/bin", "/usr/local/bin", "/opt", "/home"] {
            let path = PathBuf::from(p);
            if path.is_dir() { roots.push(path); }
        }
        if let Ok(home) = std::env::var("HOME") {
            roots.push(PathBuf::from(&home).join(".local/bin"));
            roots.push(PathBuf::from(&home).join("Applications"));
        }
    }

    // Deduplicate while preserving order.
    let mut seen = HashSet::new();
    roots.retain(|p| seen.insert(p.clone()));
    roots
}

#[allow(dead_code)]
fn dirs_home() -> Option<PathBuf> {
    std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok().map(PathBuf::from)
}

// ---------------------------------------------------------------------------
// Plain-executable scanner
// ---------------------------------------------------------------------------

/// Recursively walk `folder` and return every file whose extension is in
/// `extensions` (default: `["exe", "bat", "cmd", "sh", "lnk", "app"]`).
pub fn scan_executables(folder: &Path, extensions: Option<&[&str]>) -> Vec<ExecutableScanResult> {
    let default_exts = ["exe", "bat", "cmd", "sh", "lnk", "app"];
    let ext_set: HashSet<&str> = extensions.unwrap_or(&default_exts).iter().copied().collect();

    let mut results: Vec<ExecutableScanResult> = Vec::new();
    for entry in WalkDir::new(folder).max_depth(5).into_iter().flatten() {
        if !entry.file_type().is_file() { continue; }
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if !ext_set.contains(ext.as_str()) { continue; }
        let title = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
        results.push(ExecutableScanResult {
            path: path.to_string_lossy().to_string(),
            title,
        });
    }

    results.sort_by(|a, b| a.title.cmp(&b.title));
    results
}
