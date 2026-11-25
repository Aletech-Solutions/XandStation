//! Portable per-game launch-metadata sidecar.
//!
//! When a game is archived to XandVault, its DB row (executable path,
//! emulator association, etc.) stays behind in *this* machine's SQLite
//! database — the vault node only ever moves the folder's bytes. That means
//! a game restored (or pulled from a peer via the Marketplace) onto another
//! machine, or even back onto this one after its files landed in a different
//! folder, has no way to know how to launch itself.
//!
//! To fix that we drop a small `.xandstation-meta.json` file at the root of
//! the game's folder right before archiving. Because it travels inside the
//! folder itself, it survives any transfer mechanism (XandVault rclone copy,
//! a manual USB copy, whatever) without needing help from the vault node.
//! All paths inside it are relative to the folder so they remain valid no
//! matter which drive letter or absolute path the folder ends up under.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::domain::emulator::EmulatorProfile;
use crate::domain::game::Game;

pub const SIDECAR_FILENAME: &str = ".xandstation-meta.json";
const SCHEMA_VERSION: u32 = 1;

/// A portable reference to an emulator profile: the `built_in_profile_id` is
/// shared by every XandStation install that has the same bundled emulator
/// registered (the most reliable cross-machine match); name + platforms are
/// a best-effort fallback for custom, user-defined profiles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorProfileRef {
    pub built_in_profile_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub platforms: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameMetadataSidecar {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub title: String,
    pub platform: String,
    pub is_emulated: bool,
    #[serde(default)]
    pub executable_relative_path: Option<String>,
    #[serde(default)]
    pub rom_relative_path: Option<String>,
    #[serde(default)]
    pub emulator_profile: Option<EmulatorProfileRef>,
    #[serde(default)]
    pub launch_arguments: Option<String>,
    #[serde(default)]
    pub working_directory_relative_path: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub developers: Vec<String>,
    #[serde(default)]
    pub publishers: Vec<String>,
    #[serde(default)]
    pub release_year: Option<i64>,
}

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

/// Express `absolute` (if it's actually inside `folder`) as a `/`-separated
/// path relative to `folder`. Returns `None` for anything empty or outside
/// the folder — storing an absolute/foreign path would just be misleading.
fn to_relative(folder: &Path, absolute: &str) -> Option<String> {
    if absolute.trim().is_empty() {
        return None;
    }
    Path::new(absolute)
        .strip_prefix(folder)
        .ok()
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
}

fn to_absolute(folder: &Path, relative: &str) -> String {
    folder
        .join(relative.replace('/', std::path::MAIN_SEPARATOR_STR))
        .to_string_lossy()
        .to_string()
}

/// Snapshot the DB row's launch config into a portable sidecar, expressing
/// paths relative to the folder that's about to be archived.
pub fn build_sidecar(
    game: &Game,
    folder: &Path,
    emulator_profile: Option<&EmulatorProfile>,
) -> GameMetadataSidecar {
    let is_emulated = game.emulator_profile_id.is_some();
    GameMetadataSidecar {
        schema_version: SCHEMA_VERSION,
        title: game.title.clone(),
        platform: game.platform.clone(),
        is_emulated,
        executable_relative_path: if is_emulated {
            None
        } else {
            to_relative(folder, &game.executable_path)
        },
        rom_relative_path: game
            .rom_path
            .as_deref()
            .and_then(|p| to_relative(folder, p)),
        emulator_profile: emulator_profile.map(|p| EmulatorProfileRef {
            built_in_profile_id: p.built_in_profile_id.clone(),
            name: p.name.clone(),
            platforms: p.platforms.clone(),
        }),
        launch_arguments: game.launch_arguments.clone(),
        working_directory_relative_path: game
            .working_directory
            .as_deref()
            .and_then(|p| to_relative(folder, p)),
        description: game.description.clone(),
        genres: game.genres.clone(),
        developers: game.developers.clone(),
        publishers: game.publishers.clone(),
        release_year: game.release_year,
    }
}

/// Best-effort write — a failure here should never block an archive, it just
/// means the destination will need manual configuration later.
pub fn write_sidecar(folder: &Path, sidecar: &GameMetadataSidecar) {
    let path = folder.join(SIDECAR_FILENAME);
    match serde_json::to_vec_pretty(sidecar) {
        Ok(bytes) => {
            if let Err(e) = std::fs::write(&path, bytes) {
                eprintln!("[xandstation] game_metadata: failed to write {}: {e}", path.display());
            }
        }
        Err(e) => eprintln!("[xandstation] game_metadata: failed to serialize sidecar: {e}"),
    }
}

pub fn read_sidecar(folder: &Path) -> Option<GameMetadataSidecar> {
    let bytes = std::fs::read(folder.join(SIDECAR_FILENAME)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Launch config resolved against a (possibly brand new) folder location and
/// this machine's locally installed emulator profiles.
pub struct ResolvedLaunch {
    pub executable_path: String,
    pub rom_path: Option<String>,
    pub working_directory: Option<String>,
    pub emulator_profile_id: Option<String>,
    /// True when everything needed to launch the game was found: the exe
    /// exists on disk (native), or the ROM exists and a local emulator
    /// profile was matched (emulated). False means the caller should still
    /// apply whatever was resolved, but also prompt the user to confirm/fill
    /// in the rest.
    pub fully_resolved: bool,
}

pub fn resolve_launch(
    sidecar: &GameMetadataSidecar,
    folder: &Path,
    all_profiles: &[EmulatorProfile],
) -> ResolvedLaunch {
    let working_directory = sidecar
        .working_directory_relative_path
        .as_deref()
        .map(|r| to_absolute(folder, r));

    if sidecar.is_emulated {
        let rom_path = sidecar
            .rom_relative_path
            .as_deref()
            .map(|r| to_absolute(folder, r));
        let matched = sidecar.emulator_profile.as_ref().and_then(|reference| {
            all_profiles.iter().find(|p| {
                match (&p.built_in_profile_id, &reference.built_in_profile_id) {
                    (Some(a), Some(b)) => a == b,
                    _ => {
                        p.name.eq_ignore_ascii_case(&reference.name)
                            && p.platforms.iter().any(|pl| reference.platforms.contains(pl))
                    }
                }
            })
        });
        let rom_exists = rom_path.as_deref().is_some_and(|p| Path::new(p).is_file());
        ResolvedLaunch {
            executable_path: String::new(),
            fully_resolved: matched.is_some() && rom_exists,
            emulator_profile_id: matched.map(|p| p.id.clone()),
            rom_path,
            working_directory,
        }
    } else {
        let executable_path = sidecar
            .executable_relative_path
            .as_deref()
            .map(|r| to_absolute(folder, r))
            .unwrap_or_default();
        let exists = !executable_path.is_empty() && Path::new(&executable_path).is_file();
        ResolvedLaunch {
            fully_resolved: exists,
            executable_path,
            rom_path: None,
            emulator_profile_id: None,
            working_directory,
        }
    }
}

/// Best-effort scan for likely launch executables, to suggest to the user
/// when a game needs manual configuration. Shallow (a few levels deep) and
/// capped, since some game folders contain thousands of files.
pub fn suggest_executables(folder: &Path) -> Vec<String> {
    const SKIP_NAMES: &[&str] = &[
        "unins000.exe",
        "unitycrashhandler64.exe",
        "unitycrashhandler32.exe",
        "crashpad_handler.exe",
        "vc_redist.x64.exe",
        "vc_redist.x86.exe",
        "dxwebsetup.exe",
        "dotnetfx35setup.exe",
    ];
    const MAX_DEPTH: u32 = 3;
    const MAX_RESULTS: usize = 25;

    fn scan(dir: &Path, depth: u32, out: &mut Vec<String>) {
        if depth > MAX_DEPTH || out.len() >= MAX_RESULTS {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in rd.flatten() {
            if out.len() >= MAX_RESULTS {
                return;
            }
            let path = entry.path();
            if path.is_dir() {
                scan(&path, depth + 1, out);
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
                    .to_lowercase();
                if !SKIP_NAMES.contains(&name.as_str()) {
                    out.push(path.to_string_lossy().to_string());
                }
            }
        }
    }

    let mut found = Vec::new();
    scan(folder, 0, &mut found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, built_in: Option<&str>, name: &str, platforms: &[&str]) -> EmulatorProfile {
        EmulatorProfile {
            id: id.to_string(),
            emulator_id: "emu-1".to_string(),
            kind: crate::domain::emulator::EmulatorProfileKind::Builtin,
            built_in_profile_id: built_in.map(String::from),
            name: name.to_string(),
            executable_path: None,
            arguments_template: String::new(),
            working_directory: None,
            platforms: platforms.iter().map(|s| s.to_string()).collect(),
            created_at: String::new(),
        }
    }

    #[test]
    fn relative_path_roundtrips_through_absolute() {
        let folder = Path::new(r"G:\games\PRAGMATA");
        let rel = to_relative(folder, r"G:\games\PRAGMATA\Binaries\Win64\Game.exe").unwrap();
        assert_eq!(rel, "Binaries/Win64/Game.exe");
        assert_eq!(
            to_absolute(folder, &rel),
            r"G:\games\PRAGMATA\Binaries\Win64\Game.exe"
        );
    }

    #[test]
    fn native_resolve_reports_unresolved_when_exe_missing_on_disk() {
        let sidecar = GameMetadataSidecar {
            schema_version: 1,
            title: "Test".into(),
            platform: "PC".into(),
            is_emulated: false,
            executable_relative_path: Some("game.exe".into()),
            rom_relative_path: None,
            emulator_profile: None,
            launch_arguments: None,
            working_directory_relative_path: None,
            description: None,
            genres: vec![],
            developers: vec![],
            publishers: vec![],
            release_year: None,
        };
        let resolved = resolve_launch(&sidecar, Path::new(r"C:\nonexistent-folder-xyz"), &[]);
        assert!(!resolved.fully_resolved);
        assert_eq!(resolved.executable_path, r"C:\nonexistent-folder-xyz\game.exe");
    }

    #[test]
    fn emulated_resolve_matches_by_built_in_profile_id() {
        let sidecar = GameMetadataSidecar {
            schema_version: 1,
            title: "Mario".into(),
            platform: "nes".into(),
            is_emulated: true,
            executable_relative_path: None,
            rom_relative_path: Some("mario.nes".into()),
            emulator_profile: Some(EmulatorProfileRef {
                built_in_profile_id: Some("retroarch-nes".into()),
                name: "RetroArch — NES".into(),
                platforms: vec!["nes".into()],
            }),
            launch_arguments: None,
            working_directory_relative_path: None,
            description: None,
            genres: vec![],
            developers: vec![],
            publishers: vec![],
            release_year: None,
        };
        let profiles = vec![profile(
            "local-profile-1",
            Some("retroarch-nes"),
            "RetroArch NES (local name differs)",
            &["nes"],
        )];
        let resolved = resolve_launch(&sidecar, Path::new(r"D:\roms\mario"), &profiles);
        assert_eq!(resolved.emulator_profile_id.as_deref(), Some("local-profile-1"));
        // ROM file doesn't actually exist on disk in this test, so still unresolved.
        assert!(!resolved.fully_resolved);
    }
}
