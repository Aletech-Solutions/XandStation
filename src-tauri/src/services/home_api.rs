//! Home API: a small read-only HTTP API on the LAN, so the living-room TV hub (Xand Hub) can show
//! the newest games in XandStation.
//!
//! ```text
//! GET /api/home/health                       {"ok":true,"app":"XandStation","version":"…"}
//! GET /api/home/latest?limit=20&profile=X    newest games, newest first, across every engine
//!                                            profile, or only X (its id, name or subtitle,
//!                                            e.g. "Royal" or "Classic")
//! GET /api/home/art/<profile>/<game>/cover   the game's cover (or hero) image
//! ```
//!
//! Only games with a cover or hero image are listed: the hub shows posters. Each request opens
//! the profile databases read-only and closes them again, so this never writes, never migrates
//! and never holds a lock the launcher could trip over. Images are served only for paths the
//! library stores for that game, and only image files.
//!
//! It runs in two ways:
//! * inside XandStation, best effort: if the port is taken it steps aside;
//! * headless, `xandstation.exe --home-api`, for a logon task, so the TV can list games while the
//!   launcher itself is closed. That copy keeps retrying the port, so it takes over when the
//!   launcher that held it closes.
//!
//! Port 8789, or the `XANDSTATION_HOME_API_PORT` environment variable (0 turns the API off).
//! `XANDSTATION_DATA_DIR` points the headless copy at another data folder (tests).

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::sqlite::{SqliteConnectOptions, SqliteRow};
use sqlx::{Connection, Row, SqliteConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const DEFAULT_PORT: u16 = 8789;
/// Rows read per profile before duplicates are merged, so `limit` still fills afterwards.
const FETCH_PER_PROFILE: usize = 400;
const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 60;
const IDENTIFIER: &str = "com.keyce.xandstation";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const RETRY_BIND: Duration = Duration::from_secs(30);

pub fn port() -> u16 {
    std::env::var("XANDSTATION_HOME_API_PORT")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(DEFAULT_PORT)
}

/// The launcher's data folder, as Tauri resolves `app_data_dir` (Windows: %APPDATA%\<identifier>).
pub fn default_data_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("XANDSTATION_DATA_DIR") {
        if !dir.trim().is_empty() {
            return Some(PathBuf::from(dir));
        }
    }
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(IDENTIFIER))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .map(|d| d.join(IDENTIFIER))
    }
}

/// `xandstation.exe --home-api`: serve until the process is killed, no window.
pub fn run_headless() {
    let Some(app_dir) = default_data_dir() else {
        return;
    };
    let port = port();
    if port == 0 {
        return;
    }
    let log = app_dir.join("logs").join("home-api.log");
    let rt = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt,
        Err(e) => {
            log_line(&log, &format!("no runtime: {e}"));
            return;
        }
    };
    rt.block_on(async move {
        let api = HomeApi::new(app_dir);
        let mut said_busy = false;
        loop {
            match bind(port).await {
                Ok(listener) => {
                    log_line(&log, &format!("headless {VERSION} serving on :{port}"));
                    said_busy = false;
                    api.clone().serve(listener).await;
                }
                Err(e) => {
                    if !said_busy {
                        log_line(&log, &format!(":{port} busy ({e}), retrying every {}s", RETRY_BIND.as_secs()));
                        said_busy = true;
                    }
                    tokio::time::sleep(RETRY_BIND).await;
                }
            }
        }
    });
}

/// Inside the launcher: serve if the port is free, otherwise leave it to whoever has it.
pub async fn serve_in_app(app_dir: PathBuf) {
    let port = port();
    if port == 0 {
        return;
    }
    match bind(port).await {
        Ok(listener) => {
            crate::services::diag::info("home-api", format!("TV home API on :{port}"), None, serde_json::Value::Null);
            HomeApi::new(app_dir).serve(listener).await;
        }
        Err(e) => crate::services::diag::info(
            "home-api",
            format!(":{port} already in use ({e}); the headless copy is probably serving it"),
            None,
            serde_json::Value::Null,
        ),
    }
}

async fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(("0.0.0.0", port)).await
}

fn log_line(path: &Path, msg: &str) {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Small file: start over past 256 KB.
    if std::fs::metadata(path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {msg}", Utc::now().to_rfc3339());
    }
}

// ---------------------------------------------------------------- routing (pure)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtKind {
    Cover,
    Hero,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    Health,
    Latest { limit: usize, profile: Option<String> },
    Art { profile_id: String, game_id: String, kind: ArtKind },
    Preflight,
    MethodNotAllowed,
    NotFound,
}

/// Map a request line's method and target to a route.
pub fn route(method: &str, target: &str) -> Route {
    if method == "OPTIONS" {
        return Route::Preflight;
    }
    if method != "GET" && method != "HEAD" {
        return Route::MethodNotAllowed;
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let parts: Vec<String> = path.split('/').filter(|s| !s.is_empty()).map(percent_decode).collect();
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    match parts.as_slice() {
        ["api", "home", "health"] => Route::Health,
        ["api", "home", "latest"] => {
            let mut limit = DEFAULT_LIMIT;
            let mut profile = None;
            for pair in query.split('&').filter(|p| !p.is_empty()) {
                let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                let v = percent_decode(&v.replace('+', " "));
                match k {
                    "limit" => limit = v.trim().parse::<usize>().map(|n| n.clamp(1, MAX_LIMIT)).unwrap_or(DEFAULT_LIMIT),
                    "profile" if !v.trim().is_empty() => profile = Some(v.trim().to_string()),
                    _ => {}
                }
            }
            Route::Latest { limit, profile }
        }
        ["api", "home", "art", profile_id, game_id, kind] if is_id(profile_id) && is_id(game_id) => {
            let kind = match *kind {
                "cover" => ArtKind::Cover,
                "hero" => ArtKind::Hero,
                _ => return Route::NotFound,
            };
            Route::Art { profile_id: profile_id.to_string(), game_id: game_id.to_string(), kind }
        }
        _ => Route::NotFound,
    }
}

fn is_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Where a stored image lives. The library keeps local paths, and sometimes http(s) or asset: URLs.
#[derive(Debug, PartialEq, Eq)]
pub enum ImageSource {
    File(PathBuf),
    Redirect(String),
    None,
}

pub fn image_source(stored: Option<&str>, app_dir: &Path) -> ImageSource {
    let Some(s) = stored.map(str::trim).filter(|s| !s.is_empty()) else {
        return ImageSource::None;
    };
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return ImageSource::Redirect(s.to_string());
    }
    let path = if lower.starts_with("asset:") {
        // asset://localhost/<percent-encoded path>, as Tauri's convertFileSrc writes it
        let rest = s.splitn(2, "://").nth(1).unwrap_or("");
        let rest = rest.strip_prefix("localhost/").unwrap_or(rest);
        PathBuf::from(percent_decode(rest))
    } else if lower.starts_with("data:") {
        return ImageSource::None;
    } else {
        PathBuf::from(s)
    };
    let path = if path.is_absolute() { path } else { app_dir.join(path) };
    if image_mime(&path).is_some() {
        ImageSource::File(path)
    } else {
        ImageSource::None
    }
}

pub fn image_mime(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        _ => return None,
    })
}

/// Sort key for `games.created_at`: RFC 3339 from the app, or a plain "YYYY-MM-DD HH:MM:SS".
pub fn added_key(s: &str) -> i64 {
    if let Ok(d) = DateTime::parse_from_rfc3339(s.trim()) {
        return d.timestamp_millis();
    }
    for fmt in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d"] {
        if let Ok(d) = NaiveDateTime::parse_from_str(s.trim(), fmt) {
            return d.and_utc().timestamp_millis();
        }
        if let Ok(d) = chrono::NaiveDate::parse_from_str(s.trim(), fmt) {
            return d.and_hms_opt(0, 0, 0).map(|d| d.and_utc().timestamp_millis()).unwrap_or(0);
        }
    }
    0
}

/// Key that makes "Grand Theft Auto VI (VODKA)" and "Grand Theft Auto VI (CNF)" the same game:
/// lowercase, trailing "(...)" / "[...]" tags dropped, trademark signs dropped, ":" and "-" read as
/// spaces, runs of spaces collapsed. Different numbers ("Halo 3" / "Halo 4") stay different.
pub fn title_key(title: &str) -> String {
    let mut t = title.trim().to_string();
    loop {
        let trimmed = t.trim_end();
        let close = match trimmed.chars().last() {
            Some(')') => '(',
            Some(']') => '[',
            _ => break,
        };
        match trimmed.rfind(close) {
            // never strip the whole title
            Some(i) if i > 0 && !trimmed[..i].trim().is_empty() => t = trimmed[..i].to_string(),
            _ => break,
        }
    }
    let cleaned: String = t
        .chars()
        .filter(|c| !matches!(c, '\u{2122}' | '\u{AE}' | '\u{A9}'))
        .map(|c| if matches!(c, ':' | '-' | '\u{2013}' | '\u{2014}') { ' ' } else { c })
        .collect();
    cleaned.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One entry per game. The Royal profile wins (lowest profile rank), then the newest `created_at`,
/// then the newest `updated_at`. Nothing is deleted: this only decides what the hub lists.
pub fn dedupe(games: Vec<GameOut>) -> Vec<GameOut> {
    let mut groups: Vec<(String, Vec<GameOut>)> = Vec::new();
    for g in games {
        let key = title_key(&g.title);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(g),
            None => groups.push((key, vec![g])),
        }
    }
    groups
        .into_iter()
        .filter_map(|(_, mut v)| {
            v.sort_by(|a, b| {
                a.rank
                    .cmp(&b.rank)
                    .then_with(|| b.added_ms.cmp(&a.added_ms))
                    .then_with(|| b.updated_ms.cmp(&a.updated_ms))
                    .then_with(|| a.id.cmp(&b.id))
            });
            let mut it = v.into_iter();
            let mut win = it.next()?;
            for o in it {
                if o.profile != win.profile && !win.also_in.contains(&o.profile) {
                    win.also_in.push(o.profile);
                }
            }
            Some(win)
        })
        .collect()
}

// ---------------------------------------------------------------- data

#[derive(Debug, Clone, Serialize)]
pub struct ProfileOut {
    pub id: String,
    pub name: String,
    pub subtitle: Option<String>,
    #[serde(skip)]
    pub db_filename: String,
}

impl ProfileOut {
    fn label(&self) -> String {
        self.subtitle.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| self.name.clone())
    }
    fn matches(&self, wanted: &str) -> bool {
        self.id == wanted
            || self.name.eq_ignore_ascii_case(wanted)
            || self.subtitle.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(wanted))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct GameOut {
    pub id: String,
    pub title: String,
    pub profile_id: String,
    pub profile: String,
    pub platform: String,
    pub release_year: Option<i64>,
    pub genres: Vec<String>,
    pub added_at: String,
    pub storage_status: Option<String>,
    pub cover_url: Option<String>,
    pub hero_url: Option<String>,
    /// Other profiles that also have this game (the winner of a duplicate group only).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also_in: Vec<String>,
    #[serde(skip)]
    pub added_ms: i64,
    #[serde(skip)]
    pub updated_ms: i64,
    #[serde(skip)]
    pub rank: usize,
}

#[derive(Debug, Serialize)]
pub struct LatestOut {
    pub app: &'static str,
    pub version: &'static str,
    pub generated_at: String,
    pub profiles: Vec<ProfileOut>,
    pub games: Vec<GameOut>,
}

#[derive(Clone)]
pub struct HomeApi {
    app_dir: PathBuf,
}

async fn open_ro(path: &Path) -> Result<SqliteConnection> {
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .create_if_missing(false)
        .busy_timeout(Duration::from_secs(3));
    SqliteConnection::connect_with(&opts)
        .await
        .with_context(|| format!("open {}", path.display()))
}

fn safe_db_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':']) && !name.contains("..")
}

impl HomeApi {
    pub fn new(app_dir: PathBuf) -> Self {
        Self { app_dir }
    }

    /// Engine profiles from master.db; an old single-database install counts as one profile.
    pub async fn profiles(&self) -> Result<Vec<ProfileOut>> {
        let master = self.app_dir.join("master.db");
        if !master.exists() {
            let legacy = self.app_dir.join("xandstation.db");
            return Ok(if legacy.exists() {
                vec![ProfileOut { id: "main".into(), name: "XandStation".into(), subtitle: None, db_filename: "xandstation.db".into() }]
            } else {
                vec![]
            });
        }
        let mut conn = open_ro(&master).await?;
        let rows = sqlx::query("SELECT id, name, subtitle, db_filename FROM engine_profiles ORDER BY sort_order ASC, name ASC")
            .fetch_all(&mut conn)
            .await
            .context("list engine profiles")?;
        let _ = conn.close().await;
        Ok(rows
            .iter()
            .map(|r| ProfileOut {
                id: r.get("id"),
                name: r.get("name"),
                subtitle: r.try_get("subtitle").ok().flatten(),
                db_filename: r.get("db_filename"),
            })
            .filter(|p| safe_db_name(&p.db_filename))
            .collect())
    }

    pub async fn latest(&self, limit: usize, profile: Option<&str>) -> Result<LatestOut> {
        let profiles = self.profiles().await?;
        let mut games = Vec::new();
        // Royal first: the subtitle says it, else the lowest sort_order (profiles come sorted).
        let royal = profiles.iter().position(|p| p.subtitle.as_deref().is_some_and(|s| s.trim().eq_ignore_ascii_case("royal"))).unwrap_or(0);
        let rank_of = |i: usize| if i == royal { 0 } else { i + 1 };
        for (i, p) in profiles.iter().enumerate().filter(|(_, p)| profile.map_or(true, |w| p.matches(w))) {
            let db = self.app_dir.join(&p.db_filename);
            if !db.exists() {
                continue;
            }
            match self.profile_latest(p, &db, FETCH_PER_PROFILE.max(limit)).await {
                Ok(mut list) => {
                    list.iter_mut().for_each(|g| g.rank = rank_of(i));
                    games.append(&mut list)
                }
                // One unreadable profile must not hide the others.
                Err(e) => eprintln!("[xandstation] home-api: {}: {e:#}", p.db_filename),
            }
        }
        let mut games = dedupe(games);
        games.sort_by(|a, b| b.added_ms.cmp(&a.added_ms).then_with(|| a.title.cmp(&b.title)));
        games.truncate(limit);
        Ok(LatestOut { app: "XandStation", version: VERSION, generated_at: Utc::now().to_rfc3339(), profiles, games })
    }

    async fn profile_latest(&self, p: &ProfileOut, db: &Path, limit: usize) -> Result<Vec<GameOut>> {
        let mut conn = open_ro(db).await?;
        let rows = sqlx::query(
            "SELECT * FROM games \
             WHERE TRIM(COALESCE(cover_image_path, '')) <> '' OR TRIM(COALESCE(hero_image_path, '')) <> '' \
             ORDER BY created_at DESC LIMIT ?",
        )
        .bind((limit * 2 + 10) as i64) // room for rows whose image file is gone and for duplicates
        .fetch_all(&mut conn)
        .await
        .context("list games")?;
        let _ = conn.close().await;
        let mut out: Vec<GameOut> = rows
            .iter()
            .map(|r| self.game_out(p, r))
            .filter(|g| g.cover_url.is_some() || g.hero_url.is_some())
            .collect();
        out.truncate(limit);
        Ok(out)
    }

    fn game_out(&self, p: &ProfileOut, r: &SqliteRow) -> GameOut {
        let opt = |col: &str| -> Option<String> { r.try_get::<Option<String>, _>(col).ok().flatten() };
        let id: String = r.get("id");
        // Listed only when the image is really there: a file on disk or a URL.
        let art = |col: &str, kind: &str| {
            let usable = match image_source(opt(col).as_deref(), &self.app_dir) {
                ImageSource::File(path) => path.is_file(),
                ImageSource::Redirect(_) => true,
                ImageSource::None => false,
            };
            usable.then(|| format!("/api/home/art/{}/{}/{}", p.id, id, kind))
        };
        let added_at = opt("created_at").unwrap_or_default();
        GameOut {
            title: r.try_get("title").unwrap_or_default(),
            profile_id: p.id.clone(),
            profile: p.label(),
            platform: opt("platform").unwrap_or_else(|| "PC".into()),
            release_year: r.try_get::<Option<i64>, _>("release_year").ok().flatten(),
            genres: opt("genres").and_then(|g| serde_json::from_str(&g).ok()).unwrap_or_default(),
            added_ms: added_key(&added_at),
            updated_ms: added_key(&opt("updated_at").unwrap_or_default()),
            rank: 0,
            also_in: Vec::new(),
            added_at,
            storage_status: opt("storage_status"),
            cover_url: art("cover_image_path", "cover"),
            hero_url: art("hero_image_path", "hero"),
            id,
        }
    }

    /// The stored image for a game: the asked kind, else the other one.
    pub async fn art(&self, profile_id: &str, game_id: &str, kind: ArtKind) -> Result<ImageSource> {
        let Some(p) = self.profiles().await?.into_iter().find(|p| p.id == profile_id) else {
            return Ok(ImageSource::None);
        };
        let mut conn = open_ro(&self.app_dir.join(&p.db_filename)).await?;
        let row = sqlx::query("SELECT cover_image_path, hero_image_path FROM games WHERE id = ?")
            .bind(game_id)
            .fetch_optional(&mut conn)
            .await?;
        let _ = conn.close().await;
        let Some(row) = row else {
            return Ok(ImageSource::None);
        };
        let cover: Option<String> = row.try_get("cover_image_path").ok().flatten();
        let hero: Option<String> = row.try_get("hero_image_path").ok().flatten();
        let (first, second) = match kind {
            ArtKind::Cover => (cover, hero),
            ArtKind::Hero => (hero, cover),
        };
        for stored in [first, second] {
            match image_source(stored.as_deref(), &self.app_dir) {
                ImageSource::File(path) if !path.is_file() => continue,
                ImageSource::None => continue,
                found => return Ok(found),
            }
        }
        Ok(ImageSource::None)
    }

    // ------------------------------------------------------------ HTTP

    pub async fn serve(self, listener: TcpListener) {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let api = self.clone();
                    tokio::spawn(async move {
                        let _ = tokio::time::timeout(Duration::from_secs(30), api.handle(stream)).await;
                    });
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            }
        }
    }

    async fn handle(&self, mut stream: TcpStream) -> std::io::Result<()> {
        let mut buf = Vec::with_capacity(1024);
        let mut chunk = [0u8; 1024];
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 8192 {
            match tokio::time::timeout(Duration::from_secs(5), stream.read(&mut chunk)).await {
                Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
                Ok(Ok(n)) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        let head = String::from_utf8_lossy(&buf);
        let mut first = head.lines().next().unwrap_or("").split_whitespace();
        let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
        let resp = if method.is_empty() || !target.starts_with('/') {
            Response::text(400, "bad request")
        } else {
            self.respond(route(method, target)).await
        };
        resp.write(&mut stream, method == "HEAD").await
    }

    async fn respond(&self, route: Route) -> Response {
        match route {
            Route::Health => Response::json(&serde_json::json!({ "ok": true, "app": "XandStation", "version": VERSION })),
            Route::Latest { limit, profile } => match self.latest(limit, profile.as_deref()).await {
                Ok(out) => Response::json(&out),
                Err(e) => Response::json_status(500, &serde_json::json!({ "error": format!("{e:#}") })),
            },
            Route::Art { profile_id, game_id, kind } => match self.art(&profile_id, &game_id, kind).await {
                Ok(ImageSource::File(path)) => match tokio::fs::read(&path).await {
                    Ok(bytes) => Response {
                        status: 200,
                        content_type: image_mime(&path).unwrap_or("application/octet-stream").into(),
                        cache: "public, max-age=86400",
                        location: None,
                        body: bytes,
                    },
                    Err(_) => Response::text(404, "not found"),
                },
                Ok(ImageSource::Redirect(url)) => Response { status: 302, content_type: "text/plain".into(), cache: "public, max-age=3600", location: Some(url), body: vec![] },
                Ok(ImageSource::None) => Response::text(404, "not found"),
                Err(e) => Response::text(500, &format!("{e:#}")),
            },
            Route::Preflight => Response { status: 204, content_type: "text/plain".into(), cache: "no-store", location: None, body: vec![] },
            Route::MethodNotAllowed => Response::text(405, "method not allowed"),
            Route::NotFound => Response::text(404, "not found"),
        }
    }
}

struct Response {
    status: u16,
    content_type: String,
    cache: &'static str,
    location: Option<String>,
    body: Vec<u8>,
}

impl Response {
    fn text(status: u16, msg: &str) -> Self {
        Self { status, content_type: "text/plain; charset=utf-8".into(), cache: "no-store", location: None, body: msg.as_bytes().to_vec() }
    }
    fn json<T: Serialize>(v: &T) -> Self {
        Self::json_status(200, v)
    }
    fn json_status<T: Serialize>(status: u16, v: &T) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8".into(),
            cache: "no-store",
            location: None,
            body: serde_json::to_vec(v).unwrap_or_else(|_| b"{}".to_vec()),
        }
    }
    async fn write(self, stream: &mut TcpStream, head_only: bool) -> std::io::Result<()> {
        let reason = match self.status {
            200 => "OK",
            204 => "No Content",
            302 => "Found",
            400 => "Bad Request",
            404 => "Not Found",
            405 => "Method Not Allowed",
            _ => "Internal Server Error",
        };
        let mut head = format!(
            "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: {}\r\n\
             Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\
             X-Content-Type-Options: nosniff\r\nConnection: close\r\n",
            self.status,
            self.content_type,
            self.body.len(),
            self.cache
        );
        if let Some(loc) = &self.location {
            head.push_str(&format!("Location: {loc}\r\n"));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).await?;
        if !head_only {
            stream.write_all(&self.body).await?;
        }
        stream.flush().await?;
        let _ = stream.shutdown().await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes() {
        assert_eq!(route("GET", "/api/home/health"), Route::Health);
        assert_eq!(route("HEAD", "/api/home/health"), Route::Health);
        assert_eq!(route("GET", "/api/home/latest"), Route::Latest { limit: DEFAULT_LIMIT, profile: None });
        assert_eq!(
            route("GET", "/api/home/latest?limit=7&profile=Royal"),
            Route::Latest { limit: 7, profile: Some("Royal".into()) }
        );
        assert_eq!(route("GET", "/api/home/latest?limit=9999"), Route::Latest { limit: MAX_LIMIT, profile: None });
        assert_eq!(route("GET", "/api/home/latest?limit=0"), Route::Latest { limit: 1, profile: None });
        assert_eq!(route("GET", "/api/home/latest?limit=abc&profile="), Route::Latest { limit: DEFAULT_LIMIT, profile: None });
        assert_eq!(
            route("GET", "/api/home/latest?profile=Classic%20PS2"),
            Route::Latest { limit: DEFAULT_LIMIT, profile: Some("Classic PS2".into()) }
        );
        assert_eq!(
            route("GET", "/api/home/art/p-1/82e0204e-c5a5/cover"),
            Route::Art { profile_id: "p-1".into(), game_id: "82e0204e-c5a5".into(), kind: ArtKind::Cover }
        );
        assert_eq!(route("GET", "/api/home/art/p/g/icon"), Route::NotFound);
        assert_eq!(route("GET", "/api/home/art/..%2F..%2Fx/g/cover"), Route::NotFound);
        assert_eq!(route("GET", "/api/home/art/p/g%5C..%5Cx/cover"), Route::NotFound);
        assert_eq!(route("GET", "/"), Route::NotFound);
        assert_eq!(route("POST", "/api/home/latest"), Route::MethodNotAllowed);
        assert_eq!(route("OPTIONS", "/api/home/latest"), Route::Preflight);
    }

    #[test]
    fn decodes_percent() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("C%3A%5CUsers"), "C:\\Users");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("%c3%a9"), "é");
    }

    #[test]
    fn image_sources() {
        let dir = Path::new("/data/xs");
        assert_eq!(image_source(None, dir), ImageSource::None);
        assert_eq!(image_source(Some("  "), dir), ImageSource::None);
        assert_eq!(image_source(Some("https://x/y.jpg"), dir), ImageSource::Redirect("https://x/y.jpg".into()));
        assert_eq!(image_source(Some("data:image/png;base64,AAA"), dir), ImageSource::None);
        assert_eq!(image_source(Some("/srv/a/cover.PNG"), dir), ImageSource::File("/srv/a/cover.PNG".into()));
        assert_eq!(image_source(Some("image_cache/a.webp"), dir), ImageSource::File("/data/xs/image_cache/a.webp".into()));
        assert_eq!(image_source(Some("asset://localhost/%2Fsrv%2Fb.jpg"), dir), ImageSource::File("/srv/b.jpg".into()));
        // never anything that isn't an image
        assert_eq!(image_source(Some("/etc/passwd"), dir), ImageSource::None);
        assert_eq!(image_source(Some("/data/xs/master.db"), dir), ImageSource::None);
    }

    #[test]
    fn added_keys_sort() {
        let rfc = added_key("2026-12-13T18:00:00+00:00");
        let rfc_z = added_key("2026-12-13T18:00:00.123Z");
        let plain = added_key("2026-12-13 18:00:00");
        let day = added_key("2026-12-14");
        assert_eq!(rfc, plain);
        assert!(rfc_z > rfc && day > rfc_z);
        assert_eq!(added_key("garbage"), 0);
    }

    #[test]
    fn title_keys() {
        assert_eq!(title_key("Grand Theft Auto VI (VODKA)"), title_key("Grand Theft Auto VI (CNF)"));
        assert_eq!(title_key("Grand Theft Auto VI (VODKA)"), title_key("Grand Theft Auto VI"));
        assert_eq!(title_key("Halo [USA] (v1.2)"), "halo");
        assert_eq!(title_key("Marvel\u{2019}s  Spider-Man\u{2122}"), title_key("marvel\u{2019}s spider man"));
        assert_eq!(title_key("God of War: Ragnarok"), title_key("God of War - Ragnarok"));
        assert_ne!(title_key("Halo 3"), title_key("Halo 4"));
        assert_ne!(title_key("God of War"), title_key("God of War II"));
        assert_eq!(title_key("(Untitled)"), "(untitled)");
    }

    fn g(id: &str, title: &str, profile: &str, rank: usize, added: &str) -> GameOut {
        GameOut {
            id: id.into(), title: title.into(), profile_id: profile.into(), profile: profile.into(), platform: "PC".into(),
            release_year: None, genres: vec![], added_at: added.into(), storage_status: None, cover_url: None, hero_url: None,
            also_in: vec![], added_ms: added_key(added), updated_ms: added_key(added), rank,
        }
    }

    #[test]
    fn dedupe_prefers_royal_then_newest() {
        let out = dedupe(vec![
            g("a", "Grand Theft Auto VI", "Royal", 0, "2026-12-01"),
            g("b", "Grand Theft Auto VI (VODKA)", "Royal", 0, "2026-12-13"),
            g("c", "Grand Theft Auto VI (CNF)", "Classic", 1, "2026-12-14"),
            g("d", "Halo 3", "Classic", 1, "2026-01-01"),
            g("e", "Halo 4", "Classic", 1, "2026-01-02"),
            g("f", "Only Classic (USA)", "Classic", 1, "2026-02-01"),
        ]);
        let mut ids: Vec<&str> = out.iter().map(|x| x.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["b", "d", "e", "f"]);
        let win = out.iter().find(|x| x.id == "b").unwrap();
        assert_eq!(win.also_in, ["Classic"]);
    }

    #[test]
    fn db_names() {
        assert!(safe_db_name("xandstation-1779220519.db"));
        assert!(!safe_db_name("../x.db"));
        assert!(!safe_db_name("C:\\x.db"));
        assert!(!safe_db_name(""));
    }

    /// End to end against a throwaway data folder: master.db with two profiles, newest first,
    /// art served from disk, profile filter, unknown ids.
    #[tokio::test]
    async fn latest_and_art() {
        let dir = std::env::temp_dir().join(format!("xs-home-api-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("image_cache")).unwrap();
        std::fs::write(dir.join("image_cache/g1_cover.png"), b"\x89PNG fake").unwrap();

        let rw = |name: &str| SqliteConnectOptions::new().filename(dir.join(name)).create_if_missing(true);
        let mut m = SqliteConnection::connect_with(&rw("master.db")).await.unwrap();
        sqlx::query(include_str!("../../migrations/0008_master_db.sql")).execute(&mut m).await.unwrap();
        for (id, name, sub, db, order) in [("p1", "XandStation", "Royal", "royal.db", 0), ("p2", "XandStation", "Classic", "classic.db", 1)] {
            sqlx::query("INSERT INTO engine_profiles (id, name, subtitle, db_filename, sort_order, created_at, updated_at) VALUES (?, ?, ?, ?, ?, 'x', 'x')")
                .bind(id).bind(name).bind(sub).bind(db).bind(order).execute(&mut m).await.unwrap();
        }
        m.close().await.unwrap();

        let games = [
            ("royal.db", "g1", "GTA VI", "image_cache/g1_cover.png", None, "2026-12-13T10:00:00+00:00"),
            ("royal.db", "g2", "No Art", "", None, "2026-12-15T10:00:00+00:00"),
            ("classic.db", "g3", "Vice City", "https://img/vc.jpg", Some("image_cache/missing.png"), "2026-12-14 09:00:00"),
            ("classic.db", "g4", "Old One", "image_cache/old.png", None, "2026-01-01T00:00:00Z"),
        ];
        for db in ["royal.db", "classic.db"] {
            let mut c = SqliteConnection::connect_with(&rw(db)).await.unwrap();
            sqlx::query(include_str!("../../migrations/0001_initial.sql")).execute(&mut c).await.unwrap();
            for (gdb, id, title, cover, hero, at) in games.iter() {
                if *gdb != db {
                    continue;
                }
                sqlx::query("INSERT INTO games (id, title, cover_image_path, hero_image_path, executable_path, platform, genres, created_at, updated_at) VALUES (?, ?, ?, ?, 'x.exe', 'PC', '[\"Action\"]', ?, ?)")
                    .bind(id).bind(title).bind(cover).bind(hero).bind(at).bind(at).execute(&mut c).await.unwrap();
            }
            c.close().await.unwrap();
        }

        let api = HomeApi::new(dir.clone());
        let all = api.latest(10, None).await.unwrap();
        let ids: Vec<&str> = all.games.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["g3", "g1"], "newest first; no art, or an image file that is gone, is left out");
        assert_eq!(all.profiles.len(), 2);
        assert_eq!(all.games[0].profile, "Classic");
        assert_eq!(all.games[1].genres, ["Action"]);
        assert_eq!(all.games[1].cover_url.as_deref(), Some("/api/home/art/p1/g1/cover"));
        assert_eq!(all.games[1].hero_url, None);
        assert_eq!(all.games[0].hero_url, None, "hero file missing on disk");
        assert!(all.games[1].storage_status.is_none(), "0001 schema has no storage_status column");

        // the same game in both profiles: only the Royal one (newest of its entries) is listed
        for db in ["royal.db", "classic.db"] {
            let mut c = SqliteConnection::connect_with(&rw(db)).await.unwrap();
            let rows: &[(&str, &str, &str)] = if db == "royal.db" {
                &[("v1", "Grand Theft Auto VI", "2026-12-01T10:00:00+00:00"), ("v2", "Grand Theft Auto VI (VODKA)", "2026-12-13T10:00:00+00:00")]
            } else {
                &[("v3", "Grand Theft Auto VI (CNF)", "2026-12-20 09:00:00")]
            };
            for (id, title, at) in rows {
                sqlx::query("INSERT INTO games (id, title, cover_image_path, executable_path, platform, genres, created_at, updated_at) VALUES (?, ?, 'https://img/x.jpg', 'x.exe', 'PC', '[]', ?, ?)")
                    .bind(id).bind(title).bind(at).bind(at).execute(&mut c).await.unwrap();
            }
            c.close().await.unwrap();
        }
        let dd = api.latest(10, None).await.unwrap();
        let gta: Vec<&GameOut> = dd.games.iter().filter(|g| g.title.starts_with("Grand Theft")).collect();
        assert_eq!(gta.len(), 1);
        assert_eq!((gta[0].id.as_str(), gta[0].profile.as_str()), ("v2", "Royal"));
        assert_eq!(gta[0].also_in, ["Classic"]);
        for id in ["v1", "v2", "v3"] {
            let mut c = SqliteConnection::connect_with(&rw(if id == "v3" { "classic.db" } else { "royal.db" })).await.unwrap();
            sqlx::query("DELETE FROM games WHERE id = ?").bind(id).execute(&mut c).await.unwrap();
            c.close().await.unwrap();
        }

        let royal = api.latest(10, Some("royal")).await.unwrap();
        assert_eq!(royal.games.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["g1"]);
        assert_eq!(api.latest(1, None).await.unwrap().games.len(), 1);

        assert_eq!(api.art("p1", "g1", ArtKind::Cover).await.unwrap(), ImageSource::File(dir.join("image_cache/g1_cover.png")));
        assert_eq!(api.art("p1", "g1", ArtKind::Hero).await.unwrap(), ImageSource::File(dir.join("image_cache/g1_cover.png")), "falls back to the cover");
        assert_eq!(api.art("p2", "g3", ArtKind::Hero).await.unwrap(), ImageSource::Redirect("https://img/vc.jpg".into()), "missing hero file, cover URL instead");
        assert_eq!(api.art("p1", "nope", ArtKind::Cover).await.unwrap(), ImageSource::None);
        assert_eq!(api.art("p9", "g1", ArtKind::Cover).await.unwrap(), ImageSource::None);

        // read-only: nothing new appears next to the databases (no -wal/-journal files)
        let names: Vec<String> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(names.iter().all(|n| !n.ends_with("-wal") && !n.ends_with("-journal")), "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
