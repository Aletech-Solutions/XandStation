//! Trailer download / lookup service.
//!
//! Trailers are stored as `<app_data>/trailers/<game_id>.<ext>` so the
//! frontend can serve them via Tauri's asset protocol with a single
//! filesystem check. Trailer downloads use the bundled yt-dlp binary
//! installed via `services::ytdlp`.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tokio::process::Command;

use crate::services::ytdlp;

/// `<app_data>/trailers/`. Created on demand.
pub fn trailers_dir(app: &AppHandle) -> Result<PathBuf> {
    let app_dir = app
        .path()
        .app_data_dir()
        .context("Failed to resolve app data directory")?;
    let dir = app_dir.join("trailers");
    std::fs::create_dir_all(&dir).with_context(|| {
        format!("Failed to create trailers directory at {}", dir.display())
    })?;
    Ok(dir)
}

/// Final-output video extensions we accept as a "completed trailer".
/// Excludes yt-dlp's intermediate / partial extensions like `.part`,
/// `.ytdl`, `.f<num>.mp4`, `.frag*` so we never report a half-downloaded
/// file as success.
const VIDEO_EXTS: &[&str] = &["mp4", "mkv", "webm", "m4v", "mov", "flv"];

/// Returns the on-disk path of a downloaded trailer for `game_id`, or
/// None if no trailer file exists. Looks for any video extension because
/// yt-dlp may produce mp4 / webm / mkv depending on the source format.
///
/// Accepts only files of the form `<game_id>.<video_ext>` — that excludes
/// yt-dlp intermediates like `<game_id>.f137.mp4` (format-specific
/// adaptive stream) which would otherwise be reported as success.
pub fn trailer_path_if_exists(app: &AppHandle, game_id: &str) -> Result<Option<PathBuf>> {
    let dir = trailers_dir(app)?;
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(_) => return Ok(None),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
            continue;
        };
        if stem == game_id && VIDEO_EXTS.contains(&ext.to_ascii_lowercase().as_str()) {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

/// Remove any leftover files for `game_id` (intermediate `.f137.mp4`,
/// `.part`, `.ytdl`, etc.) so a fresh download starts from a clean slate
/// and can never be confused by stale artifacts.
fn cleanup_partial_files(app: &AppHandle, game_id: &str) {
    let Ok(dir) = trailers_dir(app) else { return };
    let prefix = format!("{game_id}.");
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(|s| s.to_string()) else {
            continue;
        };
        if name.starts_with(&prefix) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Detect whether `ffmpeg` is available on the host. Used to decide
/// whether yt-dlp can safely merge separate video+audio streams (1080p)
/// or whether we have to stick to single-file pre-merged formats (720p
/// max on YouTube). Checks `PATH` via a `--version` probe.
async fn ffmpeg_available() -> bool {
    let mut cmd = Command::new(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" });
    cmd.arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null());
    ytdlp::hide_window(&mut cmd);
    matches!(cmd.status().await, Ok(s) if s.success())
}

/// Pick a yt-dlp format selector appropriate for the host:
///  - With FFmpeg: prefer 720p–1080p via merged adaptive streams,
///    with any-best fallbacks so the download never fails.
///  - Without FFmpeg: only single-file pre-merged formats. Prefer
///    720p explicitly, then fall back to the best available.
fn format_selector(ffmpeg: bool) -> &'static str {
    if ffmpeg {
        // Prefer adaptive streams at 720p+ (up to 1080p), then any merged ≥720p,
        // then any adaptive combo, then absolute best available.
        "bv*[height>=720][height<=1080]+ba/b[height>=720][height<=1080]/bv*[height<=1080]+ba/b[height<=1080]/bv*+ba/b"
    } else {
        // Pre-merged only. Prefer ≥720p, then best available single-file.
        "b[height>=720][height<=1080]/b[height<=1080]/b"
    }
}

// ---------------------------------------------------------------------------
// Download path — relies on yt-dlp's own selector and FFmpeg detection
// ---------------------------------------------------------------------------
//
// IMPORTANT: We deliberately do NOT pin a `player_client` — the
// `tv_embedded` client we used previously was REMOVED from yt-dlp in
// January 2026 (yt-dlp/yt-dlp#15787). Forcing it produces "Requested
// format is not available" on every video. yt-dlp's default client
// selection (web, tv_simply, ios, android, …) handles age-gating and
// SABR streaming correctly.
//
// We use `--print after_move:filepath` so yt-dlp tells us the exact
// output path it wrote. That removes all guesswork around extensions
// and intermediate filenames.

/// Parse the last absolute path printed by yt-dlp's
/// `--print after_move:filepath` flag from the captured stdout.
fn parse_after_move_path(stdout: &str) -> Option<PathBuf> {
    stdout
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.exists())
        .last()
}

/// Run yt-dlp with a YouTube search query and download the first match
/// into `<trailers>/<game_id>.<ext>`.
pub async fn download_trailer(
    app: &AppHandle,
    game_id: &str,
    query: &str,
) -> Result<PathBuf> {
    let ytdlp_exe = ytdlp::ytdlp_path(app)?;
    if !ytdlp_exe.exists() {
        return Err(anyhow!(
            "yt-dlp is not installed yet. Open Settings and click \"Install yt-dlp\"."
        ));
    }

    // Wipe any existing trailer (final or partial) so we never confuse a
    // stale artifact for a new successful download.
    cleanup_partial_files(app, game_id);

    let dir = trailers_dir(app)?;
    let output_template = dir.join(format!("{game_id}.%(ext)s"));
    let ffmpeg = ffmpeg_available().await;
    let fmt = format_selector(ffmpeg);
    let search = format!("ytsearch5:{query}");

    let mut args: Vec<&str> = vec![
        "-f",
        fmt,
        "--no-playlist",
        "--no-warnings",
        "--match-filter",
        "!is_live & !was_live",
        "--max-downloads",
        "1",
        "--no-abort-on-error",
        // Print the absolute path of the final (post-move) file. This is
        // the source of truth for where the trailer ended up.
        "--print",
        "after_move:filepath",
    ];
    if ffmpeg {
        args.extend_from_slice(&["--merge-output-format", "mp4"]);
    }
    args.push("-o");

    let mut cmd = Command::new(&ytdlp_exe);
    cmd.args(&args)
        .arg(&output_template)
        .arg(&search)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    ytdlp::hide_window(&mut cmd);

    let output = cmd
        .output()
        .await
        .with_context(|| format!("Failed to invoke yt-dlp at {}", ytdlp_exe.display()))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    // 1. Source of truth: the path yt-dlp printed.
    if let Some(p) = parse_after_move_path(&stdout) {
        cleanup_partial_files_except(app, game_id, &p);
        return Ok(p);
    }
    // 2. Fallback: scan the trailers dir for `<game_id>.<video_ext>`.
    if let Ok(Some(p)) = trailer_path_if_exists(app, game_id) {
        return Ok(p);
    }

    // Nothing usable on disk — clean up any partials and surface the real error.
    cleanup_partial_files(app, game_id);

    let code = output.status.code();
    let combined = format!("{stdout}{stderr}").trim().to_string();
    Err(anyhow!(
        "yt-dlp exited with status {:?}: {}",
        code,
        if combined.is_empty() { "(no output)".into() } else { combined }
    ))
}

/// After a successful download, remove any sibling artifacts (e.g.
/// `<game_id>.f137.mp4`) so only the final video file remains.
fn cleanup_partial_files_except(app: &AppHandle, game_id: &str, keep: &Path) {
    let Ok(dir) = trailers_dir(app) else { return };
    let prefix = format!("{game_id}.");
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(|s| s.to_string()) else {
            continue;
        };
        if name.starts_with(&prefix) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Delete the trailer file for `game_id` if it exists. Idempotent.
pub async fn delete_trailer(app: &AppHandle, game_id: &str) -> Result<()> {
    if let Some(p) = trailer_path_if_exists(app, game_id)? {
        tokio::fs::remove_file(&p)
            .await
            .with_context(|| format!("Failed to delete {}", p.display()))?;
    }
    Ok(())
}

/// Build a sensible default search query for a game.  We append
/// "official game trailer" so YouTube's search prefers the canonical
/// publisher upload and disambiguates from movie/film trailers that
/// share a title (e.g. "The Last of Us", "Uncharted", "Resident Evil").
pub fn default_query_for(title: &str) -> String {
    format!("{} official game trailer", title.trim())
}

/// Convert any path under the trailers directory to a string suitable
/// for Tauri's asset protocol (i.e. an absolute path that the frontend
/// can pass to `convertFileSrc`).  Trailers are always inside our
/// own data dir so this is just a Path::display wrapper.
pub fn path_to_string(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

// ---------------------------------------------------------------------------
// Search (returns metadata without downloading)
// ---------------------------------------------------------------------------

/// A single YouTube search result as returned by `search_trailers`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrailerSearchResult {
    /// YouTube video ID (used to build the watch URL).
    pub id: String,
    pub title: String,
    pub channel: Option<String>,
    /// Duration in seconds.
    pub duration_seconds: Option<u64>,
    /// Best thumbnail URL from the result (may be a YouTube CDN URL).
    pub thumbnail_url: Option<String>,
    /// Full `https://www.youtube.com/watch?v=<id>` URL ready to pass to
    /// `download_trailer_by_url`.
    pub webpage_url: String,
    pub view_count: Option<u64>,
}

/// Run yt-dlp in search mode (`ytsearch10:query`) with `--flat-playlist
/// --dump-json` to retrieve metadata for the top 10 results without
/// downloading any video.  Returns up to 10 `TrailerSearchResult`s.
pub async fn search_trailers(
    app: &AppHandle,
    query: &str,
) -> Result<Vec<TrailerSearchResult>> {
    let ytdlp_exe = ytdlp::ytdlp_path(app)?;
    if !ytdlp_exe.exists() {
        return Err(anyhow!(
            "yt-dlp is not installed. Open Settings and click \"Install yt-dlp\"."
        ));
    }

    let search = format!("ytsearch10:{query}");

    let mut cmd = Command::new(&ytdlp_exe);
    cmd.args([
        "--flat-playlist",
        "--dump-json",
        "--no-warnings",
        "--quiet",
        &search,
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .stdin(Stdio::null());
    ytdlp::hide_window(&mut cmd);

    let output = cmd
        .output()
        .await
        .with_context(|| format!("Failed to invoke yt-dlp at {}", ytdlp_exe.display()))?;

    // Parse one JSON object per line; skip lines that fail to parse (e.g.
    // progress lines, empty lines, etc.)
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut results = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };

        let id = match v["id"].as_str().or_else(|| v["url"].as_str()) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => continue,
        };

        let title = v["title"].as_str().unwrap_or("(untitled)").to_string();

        // Construct the watch URL from the ID (flat-playlist may not include
        // webpage_url in all yt-dlp versions).
        let webpage_url = v["webpage_url"]
            .as_str()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("https://www.youtube.com/watch?v={id}"));

        let channel = v["channel"]
            .as_str()
            .or_else(|| v["uploader"].as_str())
            .map(|s| s.to_string());

        let duration_seconds = v["duration"].as_u64();
        let view_count = v["view_count"].as_u64();

        // Prefer the highest-quality thumbnail available.
        let thumbnail_url = pick_thumbnail(&v);

        results.push(TrailerSearchResult {
            id,
            title,
            channel,
            duration_seconds,
            thumbnail_url,
            webpage_url,
            view_count,
        });
    }

    Ok(results)
}

/// Pick the best thumbnail URL from a yt-dlp flat-playlist JSON value.
fn pick_thumbnail(v: &serde_json::Value) -> Option<String> {
    // Prefer the `thumbnails` array (sorted by quality) if present.
    if let Some(arr) = v["thumbnails"].as_array() {
        // Take the last entry — yt-dlp orders thumbnails smallest-first.
        if let Some(best) = arr.last() {
            if let Some(url) = best["url"].as_str() {
                return Some(url.to_string());
            }
        }
    }
    // Fallback to the flat `thumbnail` field.
    v["thumbnail"].as_str().map(|s| s.to_string())
}

// ---------------------------------------------------------------------------
// Download a specific video URL (no search)
// ---------------------------------------------------------------------------

/// Download the specific YouTube video at `video_url` (chosen by the user
/// from `search_trailers`) into the trailer cache for `game_id`.
pub async fn download_trailer_by_url(
    app: &AppHandle,
    game_id: &str,
    video_url: &str,
) -> Result<PathBuf> {
    let ytdlp_exe = ytdlp::ytdlp_path(app)?;
    if !ytdlp_exe.exists() {
        return Err(anyhow!(
            "yt-dlp is not installed. Open Settings and click \"Install yt-dlp\"."
        ));
    }

    cleanup_partial_files(app, game_id);

    let dir = trailers_dir(app)?;
    let output_template = dir.join(format!("{game_id}.%(ext)s"));
    let ffmpeg = ffmpeg_available().await;
    let fmt = format_selector(ffmpeg);

    let mut args: Vec<&str> = vec![
        "-f",
        fmt,
        "--no-playlist",
        "--no-warnings",
        "--print",
        "after_move:filepath",
    ];
    if ffmpeg {
        args.extend_from_slice(&["--merge-output-format", "mp4"]);
    }
    args.push("-o");

    let mut cmd = Command::new(&ytdlp_exe);
    cmd.args(&args)
        .arg(&output_template)
        .arg(video_url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    ytdlp::hide_window(&mut cmd);

    let output = cmd
        .output()
        .await
        .with_context(|| format!("Failed to invoke yt-dlp at {}", ytdlp_exe.display()))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    if let Some(p) = parse_after_move_path(&stdout) {
        cleanup_partial_files_except(app, game_id, &p);
        return Ok(p);
    }
    if let Ok(Some(p)) = trailer_path_if_exists(app, game_id) {
        return Ok(p);
    }

    cleanup_partial_files(app, game_id);

    let code = output.status.code();
    let combined = format!("{stdout}{stderr}").trim().to_string();
    Err(anyhow!(
        "yt-dlp exited with status {:?}: {}",
        code,
        if combined.is_empty() { "(no output)".into() } else { combined }
    ))
}
