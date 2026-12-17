# XandStation

A desktop gaming library and launcher built with **Tauri 2 + React + Rust**, inspired by Playnite. Runs natively on Windows and Linux — full-screen Big Picture mode for couch gaming with a gamepad, or a traditional desktop library UI with mouse and keyboard.

![Big Picture library](docs/screenshots/01-big-picture-library.png)

## Features

- **Game Library** – Add any game or application with cover art, metadata, and play-time tracking
- **Big Picture Mode** – Full-screen controller-first interface designed for DS4 / DualSense / Xbox controllers
- **Executable Launcher** – Launch games with custom arguments, working directory, and environment
- **Emulator Support** – PS2, PS3, Xbox 360, Wii U, Switch and more via PCSX2, RPCS3, Xenia, Cemu, Ryujinx
- **Controller Diagnostics** – Live event log, pad watcher, session stats; HidHide integration for clean input
- **Pre/Post Scripts** – Configure scripts that run before launch and after exit (e.g. overlays, save sync)
- **Metadata Search** – Pull game descriptions, genres, cover art from RAWG.io
- **Marketplace / Cold Storage** – Browse and restore archived games across machines on your network via [XandVault](https://github.com/Aletech-Solutions/XandVault); transfers game folders between peers with checksum-verified, resumable copies
- **Local SQLite** – All data stored locally; no account or cloud required
- **Profiles** – Multiple user profiles with separate libraries and settings

## Screenshots

### Game Details

Each game shows cover art, screenshots, play time, publisher, and a one-click Play button with controller/keyboard input selection.

![Game detail — Batman: Arkham Knight](docs/screenshots/02-game-detail-batman.png)

![Game detail — Crash Bandicoot](docs/screenshots/03-game-detail-crash.png)

![Game detail — Cyberpunk 2077](docs/screenshots/04-game-detail-cyberpunk.png)

### Top Menu & Marketplace

Press △ / T to open the top menu: profile settings, search, marketplace, and mode switching.

![Top menu](docs/screenshots/05-top-menu.png)

The Marketplace browses your archived games across paired peers on the local network and restores them on demand. Game files are transferred between machines by [XandVault](https://github.com/Aletech-Solutions/XandVault) — checksum-verified, resumable copies that keep only the games you're playing on fast storage while parking the rest on a remote tier.

![Marketplace](docs/screenshots/06-marketplace.png)

### Profile Chooser

Multiple profiles let different users keep separate libraries on the same machine.

![Profile chooser](docs/screenshots/07-profile-chooser.png)

## Prerequisites

| Tool | Version |
|------|---------|
| Node.js | 18+ |
| Rust | 1.77+ |
| Cargo | included with Rust |
| [Tauri CLI prerequisites](https://tauri.app/start/prerequisites/) | — |

On Windows you also need [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) (comes with Visual Studio).

## Setup

```bash
# Install frontend dependencies
npm install

# Optional: configure API keys for metadata
cp .env.example .env
# Edit .env and add your RAWG_API_KEY
```

## Development

```bash
npm run tauri dev
```

This starts Vite dev server + the Tauri shell. The app opens automatically.

## Build

```bash
npm run tauri build
```

The packaged installer is output to `src-tauri/target/release/bundle/`.

## Project Structure

```
XandStation/
├── src/                    # React + TypeScript frontend
│   ├── api/                # Tauri invoke wrappers
│   ├── components/
│   │   ├── bigpicture/     # Big Picture / controller UI
│   │   ├── library/        # Desktop library components
│   │   └── ui/             # Shared UI primitives
│   ├── hooks/              # Controller input hook, play-time helpers
│   ├── pages/              # LibraryPage, BigPicturePage
│   ├── store/              # Zustand state management
│   └── types/              # Shared TypeScript types
│
└── src-tauri/              # Rust backend
    ├── migrations/         # SQLite schema migrations
    └── src/
        ├── commands/       # Tauri command handlers (games, launch, metadata)
        ├── domain/         # Data models (Game, LaunchScript, Metadata)
        └── services/       # DB, Launcher, Metadata, Image Cache
```

## Adding a Game

1. Click **Add Game** in the library toolbar
2. Fill in the title and browse for the executable (`.exe`, `.bat`, `.sh`, etc.)
3. Optionally set launch arguments, working directory, and platform
4. Click **Add Game**

## Pre/Post Scripts

Scripts run before the game starts or after it exits:

1. Select a game → click the detail panel → **Pre/Post Scripts**
2. Add a **Pre-Launch** script (e.g. start Steam, enable an overlay)
3. Add a **Post-Exit** script (e.g. sync saves, close helpers)
4. Enable **Run even when game exits with error** for cleanup scripts

## Big Picture Mode

Click **Big Picture** in the sidebar or the button in the desktop header.
The interface is modeled after a console home screen and is fully usable
with a connected gamepad (DualShock 4, DualSense, Xbox controllers, or any
XInput device exposed by the browser as a "standard" gamepad).

| Input (PlayStation / Xbox) | Keyboard | Action |
|----------------------------|----------|--------|
| D-pad / Left stick ←→     | Arrow Left/Right | Navigate the focused tile |
| L1 / LB                   | Shift+Tab        | Previous category tab |
| R1 / RB                   | Tab              | Next category tab |
| ✕ Cross / A               | Enter            | Launch focused game |
| ○ Circle / B              | Escape           | Open Details (or close current overlay) |
| ◻ Square / X              | I                | Toggle favorite (in Details overlay) |
| △ Triangle / Y            | T                | Open Top Menu |
| Options / Start           | `/`              | Search |
| Share / Back              | —                | Exit Big Picture (back to Desktop Mode) |

When a controller is plugged in the on-screen prompts adapt automatically
(PS-style ✕○◻△ vs. Xbox A/B/X/Y) and a small green controller icon appears
in the top bar to confirm input is being received.

**Emergency exit:** hold D-pad Down + Cross/A (or X on Xbox pads) for 1.5 s to force-close the running game — useful when an emulator hangs.

## Emulators

XandStation supports emulated games for platforms like PS2, PS3, Xbox, GameCube, N64, and more. The emulator layer uses a three-tier model (inspired by Playnite):

1. **Definition** — bundled YAML file describing a known emulator, its executable filename pattern, launch argument template, and supported platforms.
2. **Emulator** — an installed instance you register (name + installation directory).
3. **Profile** — a launchable configuration bound to an emulator: either a built-in profile (EXE resolved via regex from the installation directory) or a custom profile (explicit executable path).

### Setting up an emulator

1. Click **Emulators** in the left sidebar.
2. Select the emulator type (PCSX2, RPCS3, xemu, DuckStation, Dolphin, Project64, or RetroArch).
3. Set the installation directory where the emulator is installed.
4. XandStation auto-creates built-in profiles for each known profile in the definition.

### Adding an emulated game manually

1. Click **Add Game**.
2. Switch the launch type toggle to **Emulated**.
3. Select an emulator profile from the dropdown.
4. Browse for the ROM or disc image file.
5. Give the game a title and click **Add Game**.

### Scan Folder — ROM import

Click **Scan Folder** → **ROMs** tab:

- Pick a folder (searched recursively).
- Select a platform — only files with matching extensions are returned.
- Select an emulator profile to associate the ROMs with at launch time.
- Check/uncheck results and click **Import**.

### Scan Folder — Emulator auto-detection

Click **Scan Folder** → **Emulators** tab. XandStation walks standard install locations (Program Files, etc.) and any extra folder you provide, matching executable filenames against the bundled definitions using regular expressions. Found emulators can be added with a single click.

### Scan Folder — Portable / plain EXE import

Click **Scan Folder** → **Executables** tab. Scan any folder for `.exe`, `.bat`, `.sh`, `.lnk`, and `.app` files and bulk-import them as native PC games.

### Launch argument template variables

Argument templates in emulator profiles support these variables:

| Variable | Value |
|----------|-------|
| `{ImagePath}` | Full path to the ROM / disc image |
| `{ImageDir}` | Directory containing the ROM |
| `{ImageName}` | Filename with extension |
| `{ImageNameNoExt}` | Filename without extension |
| `{EmulatorDir}` | Directory of the emulator executable |
| `{StartupDir}` | Same as `{EmulatorDir}` |
| `{Name}` | Game title |

Example: `-batch "{ImagePath}"` → `-batch "C:\ROMs\My Game.iso"` (the tokeniser strips the outer quotes and passes the path as a single properly-quoted argument).

### Adding a custom emulator definition

Copy any existing `emulator.yaml` from `src-tauri/resources/emulators/<name>/emulator.yaml` as a reference, then place your YAML file in:

```
<AppData>/com.xandstation.app/emulators/myemu.yaml
```

XandStation merges this on startup, overriding any bundled definition with the same `id`. Schema:

```yaml
id: myemu
name: My Emulator
website: https://example.com
profiles:
  - id: default
    name: Default
    executable_pattern: "^myemu(\\.exe)?$"
    startup_arguments: '"{ImagePath}"'
    platforms: [ps2]        # platform IDs from platforms.yaml
    image_extensions: [iso] # used for ROM scanning
    profile_files: []       # extra files required in install_dir to confirm this profile
```

## Metadata

Select a game → detail panel → **Search metadata online**. Results come from RAWG.io.
For higher rate limits add a free API key to `.env`:
```
RAWG_API_KEY=your_key_here
```

## Home API (TV hub)

XandStation serves a small read-only HTTP API on the LAN so the living-room TV's home screen
(Xand Hub) can show the newest games. Port 8789 (`XANDSTATION_HOME_API_PORT`, `0` turns it off).

| Request | Answer |
| --- | --- |
| `GET /api/home/health` | `{"ok":true,"app":"XandStation","version":"…"}` |
| `GET /api/home/latest?limit=20&profile=Royal` | newest games first, across every engine profile, or only one (id, name or subtitle); each game has `title`, `profile`, `platform`, `release_year`, `genres`, `added_at`, `cover_url`, `hero_url` |
| `GET /api/home/art/<profile id>/<game id>/cover` (or `hero`) | the game's image (falls back to the other kind) |

- **Read-only:** every request opens the profile databases read-only, and only games with an image that exists are listed. Art is served only for paths the library stores for that game, and only image files. CORS is open (`*`) for the TV app.
- **Where it runs:** inside XandStation while it's open, and headless with `xandstation.exe --home-api` (no window). The headless mode is meant for a logon scheduled task, so the TV sees the list while the launcher is closed.
- **Port sharing:** whichever starts first holds the port. The headless copy retries every 30 s and logs to `%APPDATA%\com.keyce.xandstation\logs\home-api.log`.
- **Windows firewall:** it needs an inbound allow rule for `xandstation.exe` on TCP 8789 (private network). Otherwise the first launch shows Windows' firewall prompt.
- **Installing an update:** stop the headless task first, since it holds the exe, the same as for the XandVault node.

## Related Projects

- **[XandVault](https://github.com/Aletech-Solutions/XandVault)** — Distributed game storage/archive service. Moves large game folders between machines with checksum-verified, resumable transfers. Integrates with XandStation for archive/restore from the library UI.

## License

Private — all rights reserved.