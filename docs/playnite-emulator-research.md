# Playnite Emulator Support — Research Report

> Scope: how Playnite (https://github.com/JosefNemec/Playnite) models, configures,
> launches and scans games for emulators. Intended as a design reference for a
> Tauri + React + Rust port. All citations are to Playnite's `master` branch
> source unless noted otherwise.

Quick orientation:

- Built-in emulator metadata lives under
  [`source/Playnite/Emulation/`](https://github.com/JosefNemec/Playnite/tree/master/source/Playnite/Emulation),
  with one folder per emulator inside `Emulators/` and three top-level YAML
  files (`Platforms.yaml`, `Regions.yaml`).
- Runtime/database emulator entities (the things the user installs and that get
  saved to the library DB) live under
  [`source/PlayniteSDK/Models/Emulator.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/PlayniteSDK/Models/Emulator.cs).
- Loading + accessor code is in
  [`source/Playnite/Emulators/Emulation.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Emulation.cs).
- Folder/ROM scanning is in
  [`source/Playnite/Emulators/Scanner.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Scanner.cs).
- Launching and variable substitution are in
  [`source/Playnite/Controllers/GenericGameController.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Controllers/GenericGameController.cs)
  and
  [`source/Playnite/Extensions/GameExtensions.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Extensions/GameExtensions.cs).
- The variable name constants are in
  [`source/PlayniteSDK/ExpandableVariables.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/PlayniteSDK/ExpandableVariables.cs).

---

## 1. Data model: Emulator vs. EmulatorProfile vs. Built-in vs. Custom

Playnite separates the **definition** of an emulator (static, ships with the
app) from the **instance** of an emulator (mutable, lives in the user's
library DB and points at an `InstallDir`).

### 1.1 Library-side (per-user, persisted in DB)

[`Playnite.SDK.Models.Emulator`](https://api.playnite.link/docs/api/Playnite.SDK.Models.Emulator.html)
— "Represents system emulator." Defined in
`source/PlayniteSDK/Models/Emulator.cs`. Key fields:

| Field | Type | Meaning |
| --- | --- | --- |
| `Id` | `Guid` (inherited from `DatabaseObject`) | DB primary key. |
| `Name` | `string` | Display name set by the user. |
| `InstallDir` | `string` | Filesystem path to the emulator folder. May contain `{PlayniteDir}`. |
| `BuiltInConfigId` | `string` | The `Id` field of the built-in `EmulatorDefinition` this instance is bound to (e.g. `"pcsx2"`, `"rpcs3"`, `"xemu"`). Empty if the user picked "no specification". |
| `BuiltinProfiles` | `ObservableCollection<BuiltInEmulatorProfile>` | Profiles that reference profile rows from a built-in YAML definition. |
| `CustomProfiles` | `ObservableCollection<CustomEmulatorProfile>` | Fully user-defined profiles. |
| `AllProfiles` (computed) | `List<EmulatorProfile>` | Concatenation of the two above. |
| `SelectableProfiles` (computed) | `List<EmulatorProfile>` | Same plus a synthetic "auto-select" entry. |

So an `Emulator` is a *user-installed binding* to (optionally) one
`EmulatorDefinition`, plus zero-or-more profiles of either kind.

[`EmulatorProfile`](https://api.playnite.link/docs/api/Playnite.SDK.Models.EmulatorProfile.html)
is the abstract base with the fields shared by both kinds:

```csharp
public abstract class EmulatorProfile : ObservableObject
{
    public string Id { get; set; }       // string IDs prefixed below
    public string Name { get; set; }     // user-facing label
    public string PreScript { get; set; }
    public string PostScript { get; set; }
    public string ExitScript { get; set; }
    public Type Type { get; }            // CustomEmulatorProfile or BuiltInEmulatorProfile
}
```

(Source: `source/PlayniteSDK/Models/Emulator.cs`, `EmulatorProfile` class.)

The two concrete subclasses use **distinct ID prefixes** so the same string
field can hold either kind:

```csharp
public class CustomEmulatorProfile : EmulatorProfile
{
    internal static readonly string ProfilePrefix = "#custom_";
    // Id = "#custom_" + Guid.NewGuid()
}

public class BuiltInEmulatorProfile : EmulatorProfile
{
    internal static readonly string ProfilePrefix = "#builtin_";
    // Id = "#builtin_" + Guid.NewGuid()
}
```

(Source: `source/PlayniteSDK/Models/Emulator.cs`.)

This prefix scheme is what the controller/scanner branch on
([`Scanner.cs#L219`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Scanner.cs)):

```csharp
if (scanner.EmulatorProfileId.StartsWith(CustomEmulatorProfile.ProfilePrefix, ...))      { ... }
else if (scanner.EmulatorProfileId.StartsWith(BuiltInEmulatorProfile.ProfilePrefix, ...)) { ... }
```

#### `CustomEmulatorProfile`

User-defined; carries everything needed to launch the emulator. Documented at
[CustomEmulatorProfile](https://api.playnite.link/docs/api/Playnite.SDK.Models.CustomEmulatorProfile.html).

| Field | Type | Notes |
| --- | --- | --- |
| `Executable` | `string` | Path to the emulator EXE. May contain `{EmulatorDir}`, `{PlayniteDir}`. |
| `Arguments` | `string` | Command-line template, e.g. `-fullscreen "{ImagePath}"`. |
| `WorkingDirectory` | `string` | CWD for the spawned process. |
| `ImageExtensions` | `List<string>` | ROM file extensions (no leading dot, comma-separated in the UI). |
| `Platforms` | `List<Guid>` | DB IDs of platforms (links to the user-side `Platform` table). |
| `TrackingMode` | `enum` | `Default` / `Process` / `OriginalProcess` / `Folder`. |
| `TrackingPath` | `string` | Folder watched when `TrackingMode == Folder`. |
| `StartupScript` | `string` | If non-empty, replaces the normal launch flow with a PowerShell startup script. |

#### `BuiltInEmulatorProfile`

Thin shim that points at a row in a YAML definition. The actual launch
arguments / executable regex / extensions live in the YAML, not in the DB:

| Field | Type | Notes |
| --- | --- | --- |
| `BuiltInProfileName` | `string` | Matches `EmulatorDefinitionProfile.Name` inside the parent definition (`BuiltInConfigId`). |
| `OverrideDefaultArgs` | `bool` | If true, use `CustomArguments` instead of the YAML's `StartupArguments`. |
| `CustomArguments` | `string` | User override (only used when `OverrideDefaultArgs == true`). |
| Plus the inherited `Pre/Post/Exit Script` and `Name`. |

(Source: `source/PlayniteSDK/Models/Emulator.cs`.)

### 1.2 Definition-side (ships with Playnite, read from YAML)

[`Playnite.SDK.Models.EmulatorDefinition`](https://api.playnite.link/docs/api/Playnite.SDK.Models.html)
and `EmulatorDefinitionProfile` (same file as `Emulator.cs`):

```csharp
public class EmulatorDefinition
{
    internal string DirectoryName { get; set; }            // e.g. "PCSX2", set by loader
    public string Id { get; set; }                          // e.g. "pcsx2"
    public string Name { get; set; }                        // "PCSX2"
    public string Website { get; set; }                     // "https://pcsx2.net/"
    public List<EmulatorDefinitionProfile> Profiles { get; set; }
}

public class EmulatorDefinitionProfile
{
    public string Name { get; set; }                        // "Default 64bit"
    public List<string> Platforms { get; set; }             // ["sony_playstation2"]
    public List<string> ImageExtensions { get; set; }       // ["iso","bin","chd",...]
    public List<string> ProfileFiles { get; set; }          // extra files that must exist
    public string InstallationFile { get; set; }            // optional installer regex
    public string StartupArguments { get; set; }            // template using {ImagePath} etc
    public string StartupExecutable { get; set; }           // **regex**, not literal name
    public bool ScriptStartup { get; set; }                 // if true, use startGame.ps1
    public bool ScriptGameImport { get; set; }              // if true, use importGames.ps1
}
```

### 1.3 How an Emulator entity relates to a `Game`

A library [`Game`](https://api.playnite.link/docs/api/Playnite.SDK.Models.Game.html)
does **not** hold a direct FK to an `Emulator`. The link is at the
**`GameAction`** level. Each `Game` has a `GameActions` collection where each
action is typed (`File` / `URL` / `Emulator` / `Script`). For the emulator
case the action carries:

- `EmulatorId : Guid` — the user-side `Emulator.Id`.
- `EmulatorProfileId : string` — `"#builtin_..."` or `"#custom_..."`, used to
  pick a profile out of `Emulator.AllProfiles`.
- `OverrideDefaultArgs : bool`, `Arguments`, `AdditionalArguments`.
- `SelectedRomPath` (`EmulationPlayAction` runtime extension).

Plus the `Game.Roms` collection (each `GameRom` has `Name` and `Path`) which
provides the actual ISO/ROM path that gets bound to `{ImagePath}` at launch
time.

The matching is done in
[`GameExtensions.GetCompatibleProfiles`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Extensions/GameExtensions.cs):

```csharp
foreach (var profile in emulator.CustomProfiles ?? new ObservableCollection<...>())
{
    if (profile.Platforms?.Intersect(game.PlatformIds).HasItems() == true)
        profiles.Add(profile);
}

foreach (var profile in emulator.BuiltinProfiles ?? new ObservableCollection<...>())
{
    var profDef = Emulation.GetProfile(emulator.BuiltInConfigId, profile.BuiltInProfileName);
    if (profDef == null) continue;
    if (game.Platforms.Where(a => !a.SpecificationId.IsNullOrEmpty())
                       .Any(a => profDef.Platforms.Contains(a.SpecificationId)))
        profiles.Add(profile);
}
```

So the join key is **the platform**: a custom profile compares
`Platforms : List<Guid>` against `Game.PlatformIds`; a built-in profile
compares the YAML's string platform IDs (e.g. `sony_playstation2`) against the
DB platform's `SpecificationId`.

---

## 2. Built-in emulator definitions (`emulator.yaml`)

### 2.1 On-disk layout

Loaded by [`Emulation.Definitions`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Emulation.cs):

```csharp
private static string emulatorDefDir =>
    Path.Combine(PlaynitePaths.ProgramPath, "Emulation", "Emulators");

public const string StartupScriptFileName    = "startGame.ps1";
public const string GameImportScriptFileName = "importGames.ps1";

// loader (abridged):
foreach (var dir in Directory.GetDirectories(emulatorDefDir))
{
    var manifest = Path.Combine(dir, "emulator.yaml");
    var data = Serialization.FromYamlFile<EmulatorDefinition>(manifest);
    data.DirectoryName = Path.GetFileName(dir);
    definitions.Add(data);
}
```

So each built-in emulator lives in
[`source/Playnite/Emulation/Emulators/<Name>/`](https://github.com/JosefNemec/Playnite/tree/master/source/Playnite/Emulation/Emulators)
(a directory per emulator) and contains:

- `emulator.yaml` — the `EmulatorDefinition`.
- `startGame.ps1` (optional) — used when any profile sets `ScriptStartup: true`.
- `importGames.ps1` (optional) — used when any profile sets `ScriptGameImport: true`.

There is **not** a single global `Emulators.yaml`; the design is
"one folder = one emulator", with platforms broken out into a separate
`Platforms.yaml`. As of `master` there are ~80 emulator folders (4DO,
Altirra, Atari800, Azahar, BGB, BigPEmu, BizHawk, BlastEm, Borked3DS, Cemu,
Citra, Citron, Cxbx-Reloaded, Demul, Desmume, Dolphin, DOSBox, DuckStation,
Eden, ePSXe, FBNeo, FCEUX, Flycast, FlashPlayerProjector, Fuse, Gambatte,
GBE+, Gopher64, Higan, JGenesis, KegaFusion, M64P, M64Py, MAME, mednafen,
melonDS, Mesen, mesen-s, mGBA, NanoBoyAdvance, Nestopia, NullDC, PCem,
PCSX-Reloaded-PGXP, **PCSX2**, PPSSPP, Project64, PUNES, RaLibretro,
Redream, Reicast, **RetroArch**, **RPCS3**, Ruffle, RosaliesMupenGUI,
SameBoy, ScummVM, ShadPS4, Simple64, Snes9x, Stella, Sudachi, SuperModel,
Suyu, TeknoParrot, Vita3K, VisualBoyAdvance, VisualBoyAdvance-M,
VirtualJaguar, VisualPinballX, WinUAE, WinVICE, **Xemu**, Xenia, Yabuse,
Ymir, ZSnes, etc.).

### 2.2 Schema of `emulator.yaml`

| YAML key | Type | Required | Description |
| --- | --- | --- | --- |
| `Id` | string | yes | Stable identifier (e.g. `pcsx2`). Referenced by `Emulator.BuiltInConfigId` and by `Platforms.yaml`'s `Emulators:` list. |
| `Name` | string | yes | Display name. |
| `Website` | string | no | Vendor URL, shown in UI. |
| `Profiles` | list | yes | Sequence of `EmulatorDefinitionProfile`. |
| `Profiles[].Name` | string | yes | Profile display name. |
| `Profiles[].Platforms` | list of platform `Id`s | yes | E.g. `[sony_playstation2]`. Maps to `Platforms.yaml` `Id`. |
| `Profiles[].ImageExtensions` | list of strings (no dot) | yes | ROM/disc extensions. Use a single space `' '` to mean "no extension". |
| `Profiles[].StartupExecutable` | regex | yes (unless script) | Regex matched **case-insensitively** against the file name during emulator detection and against the relative path under `InstallDir` at launch time. |
| `Profiles[].StartupArguments` | string template | conditional | Argument template using `{ImagePath}` etc. |
| `Profiles[].ProfileFiles` | list of relative paths | no | Extra files that **must exist** in the emulator folder for this profile to be considered installed (used to disambiguate, e.g. RPCS3 Qt5 vs Qt6 builds). |
| `Profiles[].InstallationFile` | regex | no | Alternative regex used during emulator scanning if `StartupExecutable` is too generic. |
| `Profiles[].ScriptStartup` | bool | no, default false | If true, run `startGame.ps1` instead of spawning the executable directly. |
| `Profiles[].ScriptGameImport` | bool | no, default false | If true, run `importGames.ps1` instead of doing extension/CRC scanning. |

### 2.3 Verbatim sample

`source/Playnite/Emulation/Emulators/PCSX2/emulator.yaml`:

```yaml
Id: pcsx2
Name: PCSX2
Website: 'https://pcsx2.net/'
Profiles:
  - Name: Default 32bit
    StartupArguments: '"{ImagePath}" --nogui --fullboot --fullscreen'
    Platforms: [sony_playstation2]
    ImageExtensions: [iso, bin, mdf, nrg, img, gz, cso, chd, m3u]
    StartupExecutable: ^pcsx2\.exe$
  - Name: Default 64bit
    StartupArguments: '"{ImagePath}" --nogui --fullboot --fullscreen'
    Platforms: [sony_playstation2]
    ImageExtensions: [iso, bin, mdf, nrg, img, gz, cso, chd, m3u]
    StartupExecutable: ^pcsx2x64\.exe$
  - Name: Default QT
    StartupArguments: '-fullscreen -slowboot -- {ImagePath}'
    Platforms: [sony_playstation2]
    ImageExtensions: [iso, bin, mdf, nrg, img, gz, cso, chd, m3u]
    StartupExecutable: ^pcsx2-qt\.exe$
  - Name: 64bit AVX2
    StartupArguments: '"{ImagePath}" --nogui --fullboot --fullscreen'
    Platforms: [sony_playstation2]
    ImageExtensions: [iso, bin, mdf, nrg, img, gz, cso, chd, m3u]
    StartupExecutable: ^pcsx2x64-avx2\.exe$
  - Name: 64bit AVX2 QT
    StartupArguments: '-fullscreen -slowboot -- {ImagePath}'
    Platforms: [sony_playstation2]
    ImageExtensions: [iso, bin, mdf, nrg, img, gz, cso, chd, m3u]
    StartupExecutable: ^pcsx2-qtx64-avx2\.exe$
  - Name: 64bit SSE4 QT
    StartupArguments: '-fullscreen -slowboot -- {ImagePath}'
    Platforms: [sony_playstation2]
    ImageExtensions: [iso, bin, mdf, nrg, img, gz, cso, chd, m3u]
    StartupExecutable: ^pcsx2-qtx64\.exe$
```

(Source: [`Emulators/PCSX2/emulator.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Emulators/PCSX2/emulator.yaml).)

The "no executable on PATH" pattern: `StartupExecutable` is **always anchored
with `^...$` and uses the literal Windows EXE name escaped**, never an absolute
path — Playnite finds the matching file by walking `InstallDir` recursively
(see §3 below).

---

## 3. How Playnite launches an emulated game

### 3.1 The variable list

[`source/PlayniteSDK/ExpandableVariables.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/PlayniteSDK/ExpandableVariables.cs):

```csharp
public class ExpandableVariables
{
    public const string InstallationDirectory = "{InstallDir}";
    public const string InstallationDirName   = "{InstallDirName}";
    public const string ImagePath             = "{ImagePath}";
    public const string ImageNameNoExtension  = "{ImageNameNoExt}";
    public const string ImageName             = "{ImageName}";
    public const string PlayniteDirectory     = "{PlayniteDir}";
    public const string Name                  = "{Name}";
    public const string Platform              = "{Platform}";
    public const string GameId                = "{GameId}";
    public const string DatabaseId            = "{DatabaseId}";
    public const string PluginId              = "{PluginId}";
    public const string Version               = "{Version}";
    public const string EmulatorDirectory     = "{EmulatorDir}";
}
```

There is **no** `{StartupDir}` in Playnite — the working directory is just a
plain field on the profile (`WorkingDirectory`) which itself can contain
`{EmulatorDir}` / `{InstallDir}`. The substitutable set is exactly the 13
constants above. See also the user-facing reference at
[`docs/manual/advanced/gameVariables.html`](https://api.playnite.link/docs/manual/advanced/gameVariables.html).

### 3.2 Where substitution happens

Substitution is done by `Game.ExpandVariables` /
`Game.StringExpand` in
[`source/Playnite/Extensions/GameExtensions.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Extensions/GameExtensions.cs).
Body (truncated for brevity):

```csharp
public static string ExpandVariables(this Game game, string inputString,
    bool fixSeparators = false, string emulatorDir = null, string romPath = null)
{
    var g = game.ExpandGame(fixSeparators, emulatorDir, romPath);
    return StringExpand(g, inputString, fixSeparators, emulatorDir, romPath);
}

private static string StringExpand(this Game game, string inputString,
    bool fixSeparators = false, string emulatorDir = null, string romPath = null)
{
    if (string.IsNullOrWhiteSpace(inputString) || !inputString.Contains('{'))
        return inputString;

    var result = inputString;
    if (!game.InstallDirectory.IsNullOrWhiteSpace())
    {
        result = result.Replace(ExpandableVariables.InstallationDirectory, game.InstallDirectory);
        result = result.Replace(ExpandableVariables.InstallationDirName,
            game.InstallDirectory.Split(Paths.DirectorySeparators,
                StringSplitOptions.RemoveEmptyEntries).LastOrDefault());
    }

    if (romPath.IsNullOrWhiteSpace() && game.Roms.HasItems())
    {
        var customPath = game.Roms[0].Path;
        if (!customPath.IsNullOrEmpty() && !Paths.ContainsInvalidPathChars(customPath))
        {
            result = result.Replace(ExpandableVariables.ImagePath, customPath);
            result = result.Replace(ExpandableVariables.ImageNameNoExtension,
                Path.GetFileNameWithoutExtension(customPath));
            result = result.Replace(ExpandableVariables.ImageName,
                Path.GetFileName(customPath));
        }
    }
    else if (!romPath.IsNullOrWhiteSpace() && !Paths.ContainsInvalidPathChars(romPath))
    {
        result = result.Replace(ExpandableVariables.ImagePath, romPath);
        result = result.Replace(ExpandableVariables.ImageNameNoExtension,
            Path.GetFileNameWithoutExtension(romPath));
        result = result.Replace(ExpandableVariables.ImageName, Path.GetFileName(romPath));
    }

    result = result.Replace(ExpandableVariables.PlayniteDirectory, PlaynitePaths.ProgramPath);
    result = result.Replace(ExpandableVariables.Name,        game.Name);
    result = result.Replace(ExpandableVariables.PluginId,    game.PluginId.ToString());
    result = result.Replace(ExpandableVariables.GameId,      game.GameId);
    result = result.Replace(ExpandableVariables.DatabaseId,  game.Id.ToString());
    result = result.Replace(ExpandableVariables.Version,     game.Version);
    result = result.Replace(ExpandableVariables.EmulatorDirectory, emulatorDir ?? string.Empty);
    var plats = game.Platforms;
    if (plats.HasItems())
        result = result.Replace(ExpandableVariables.Platform, plats?[0].Name);

    return fixSeparators ? Paths.FixSeparators(result) : result;
}
```

Three things worth noticing:

1. **It is plain string replacement**, not a templating engine. There's no
   escaping, no quoting, no expression syntax. Whatever is written between the
   braces in `StartupArguments` ends up verbatim.
2. **`{ImagePath}` is resolved either from the explicit `romPath` argument
   passed by the launcher, or from `game.Roms[0].Path` as a fallback.** This
   is how the same template works for "play this specific ROM" and for
   default launch.
3. **`fixSeparators`** runs `Paths.FixSeparators` over the result. It is
   passed `true` only for path-like fields (`Executable`, `WorkingDirectory`,
   `TrackingPath`) and `false` for argument strings — important so that
   forward slashes inside CLI flags are not destroyed.

### 3.3 How a launch is composed

[`GenericPlayController.StartEmulator`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Controllers/GenericGameController.cs)
is the heart of the launch flow. Abridged:

```csharp
public void StartEmulator(EmulationPlayAction action, bool asyncExec, ...)
{
    var emulator = database.Emulators[action.EmulatorId];
    emulator = emulator.GetClone();

    // 1. Resolve {PlayniteDir} inside InstallDir so we get a real folder.
    if (!emulator.InstallDir.IsNullOrEmpty())
    {
        emulator.InstallDir = Paths.FixSeparators(
            emulator.InstallDir.Replace(ExpandableVariables.PlayniteDirectory,
                                        PlaynitePaths.ProgramPath));
        emulator.InstallDir = CheckPath(emulator.InstallDir, ..., FileSystemItem.Directory);
        emulator.InstallDir = emulator.InstallDir.TrimEnd(Path.DirectorySeparatorChar);
    }

    // 2. Resolve the ROM path.
    var romPath = Game.ExpandVariables(action.SelectedRomPath, true,
                                       emulator.InstallDir, null);
    romPath = Paths.TrimLongPathPrefix(CheckPath(romPath, "ROM", FileSystemItem.File));

    if (currentEmuProfile is CustomEmulatorProfile emuProf)
    {
        // 3a. CUSTOM: expand all template fields against (Game, EmulatorDir, RomPath).
        var expandedProfile = emuProf.ExpandVariables(Game, emulator.InstallDir, romPath);
        expandedProfile.Executable        = CheckPath(expandedProfile.Executable, ...);
        expandedProfile.WorkingDirectory  = CheckPath(expandedProfile.WorkingDirectory, ...);

        startupArgs = expandedProfile.Arguments;
        if (!action.AdditionalArguments.IsNullOrEmpty())
            startupArgs += " " +
                Game.ExpandVariables(action.AdditionalArguments, false,
                                     emulator.InstallDir, romPath);

        startupDir  = expandedProfile.WorkingDirectory;
        startupPath = expandedProfile.Executable;
        StartEmulatorProcess(startupPath, startupArgs, startupDir, ...);
    }
    else if (currentEmuProfile is BuiltInEmulatorProfile builtIn)
    {
        // 3b. BUILT-IN: get the YAML row and walk InstallDir to find the executable.
        var profileDef = Emulation.GetProfile(emulator.BuiltInConfigId,
                                              builtIn.BuiltInProfileName);

        if (profileDef.ScriptStartup)
        {
            // Run startGame.ps1 with $Emulator, $EmulatorProfile, $RomPath.
            RunStartScriptFile(...);
        }
        else
        {
            startupDir  = emulator.InstallDir;
            startupPath = Emulation.GetExecutable(emulator.InstallDir, profileDef, true);

            startupArgs = builtIn.OverrideDefaultArgs
                ? Game.ExpandVariables(builtIn.CustomArguments,        false,
                                       emulator.InstallDir, romPath)
                : Game.ExpandVariables(profileDef.StartupArguments,    false,
                                       emulator.InstallDir, romPath);

            if (!action.AdditionalArguments.IsNullOrEmpty())
                startupArgs += " " +
                    Game.ExpandVariables(action.AdditionalArguments, false,
                                         emulator.InstallDir, romPath);

            StartEmulatorProcess(startupPath, startupArgs, startupDir, ...);
        }
    }
}
```

`Emulation.GetExecutable` in
[`Emulation.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Emulation.cs)
is the regex resolver:

```csharp
public static string GetExecutable(string directory,
                                   EmulatorDefinitionProfile profile, bool relative)
{
    var fileEnumerator = new SafeFileEnumerator(directory, "*.*", SearchOption.AllDirectories);
    foreach (var file in fileEnumerator)
    {
        if (file.Attributes.HasFlag(FileAttributes.Directory)) continue;
        var relativePath = file.FullName
            .Replace(Path.GetDirectoryName(file.FullName), "")
            .Trim(Path.DirectorySeparatorChar);
        var regex = new Regex(profile.StartupExecutable, RegexOptions.IgnoreCase);
        if (regex.IsMatch(relativePath))
            return relative ? relativePath : file.FullName;
    }
    return null;
}
```

So the user only points the `Emulator` at a folder; Playnite uses
`StartupExecutable` regex to find the right binary inside it. This is why
e.g. PCSX2 has six profiles — same `Id`/`Name`, different `StartupExecutable`
regex per binary variant.

The actual process spawn is plain
`ProcessStarter.StartProcess(path, args, workDir)` (see
`StartEmulatorProcess` in `GenericGameController.cs`).

### 3.4 `Emulator.CustomProfile.ExpandVariables`

In `EmulatorProfileExtensions`
([`GameExtensions.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Extensions/GameExtensions.cs)):

```csharp
public static CustomEmulatorProfile ExpandVariables(this CustomEmulatorProfile profile,
    Game game, string emulatorDir, string romPath)
{
    var g = game.GetCopy();
    g.Roms = new ObservableCollection<GameRom> { new GameRom("", romPath) };
    var expaded = profile.GetCopy();
    expaded.Arguments        = g.ExpandVariables(expaded.Arguments,        false, emulatorDir);
    expaded.WorkingDirectory = g.ExpandVariables(expaded.WorkingDirectory, true,  emulatorDir);
    expaded.Executable       = g.ExpandVariables(expaded.Executable,       true,  emulatorDir);
    expaded.TrackingPath     = g.ExpandVariables(expaded.TrackingPath,     true,  emulatorDir);
    return expaded;
}
```

### 3.5 Tracking modes

After spawn, the controller polls the process tree to know when the game has
exited. From [`GenericGameController.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Controllers/GenericGameController.cs)
(`StartEmulatorProcess`):

- `TrackingMode.Default` / `Process` → uses `MonitorProcessTree(process.Id)`.
- `TrackingMode.OriginalProcess` → uses `MonitorProcess(process)`.
- `TrackingMode.Directory` → watches `TrackingPath` for any executing
  process whose path is rooted there (used for emulators that fork into a
  separate process and exit the launcher).

For built-in profiles tracking is hard-wired to `TrackingMode.Process`
(`StartEmulatorProcess(... TrackingMode.Process)`).

---

## 4. ROM/game scanning ("Scan game folder")

### 4.1 The scanner config object

[`GameScannerConfig`](https://api.playnite.link/docs/api/Playnite.SDK.Models.GameScannerConfig.html)
is a saved DB entity (one per "auto-scan configuration"). Fields:

| Field | Meaning |
| --- | --- |
| `Directory` | Folder to scan (may contain `{EmulatorDir}`, `{PlayniteDir}`). |
| `EmulatorId` | DB ID of the `Emulator` to use. |
| `EmulatorProfileId` | `#builtin_...` or `#custom_...`. |
| `ScanSubfolders` | Recurse into subdirectories. |
| `ScanInsideArchives` | Open `.zip` / `.7z` / etc. and CRC their contents. |
| `MergeRelatedFiles` | Group files with the same sanitized name into one game (multi-disc). |
| `CrcExcludeFileTypes` | Patterns whose CRC won't be calculated (defaults include `chd`). |
| `ExcludedFiles` / `ExcludedDirectories` | Per-config exclude lists; supports four prefix modes (see below). |
| `ExcludeOnlineFiles` | Skip cloud-only stub files (OneDrive, Google Drive, Dropbox). |
| `UseSimplifiedOnlineFileScan` | Scan stubs without forcing download (no CRC). |
| `OverridePlatformId` | Force a platform when auto-detection fails. |
| `ImportWithRelativePaths` | Replace `EmulatorDir`/`PlayniteDir` prefixes in saved ROM paths with their tokens. |
| `InGlobalUpdate` | Whether this config runs during the global "Update library" sweep. |
| `PlayActionSettings` | Defaults for the `EmulationPlayAction` attached to imported games. |

### 4.2 Top-level scan algorithm

Entry point is `GameScanner.Scan` in
[`source/Playnite/Emulators/Scanner.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Scanner.cs):

```csharp
public List<ScannedGame> Scan(CancellationToken cancelToken,
    out List<Platform> newPlatforms,
    out List<Region>   newRegions,
    Action<string> fileScanCallback = null)
{
    var emulator = database.Emulators[scanner.EmulatorId];
    importedFiles = database.GetImportedRomFiles(emulator.InstallDir); // dedupe set
    var dirToScan = PlaynitePaths.ExpandVariables(scanner.Directory, emulator.InstallDir, true);
    fileExclusions      = ParseExclusions(dirToScan, scanner.ExcludedFiles);
    directoryExclusions = ParseExclusions(dirToScan, scanner.ExcludedDirectories);

    if (scanner.EmulatorProfileId.StartsWith(CustomEmulatorProfile.ProfilePrefix, ...))
        games = ScanDirectory(dirToScan, emulator, customProfile, ...);
    else if (scanner.EmulatorProfileId.StartsWith(BuiltInEmulatorProfile.ProfilePrefix, ...))
        games = ScanDirectory(dirToScan, emulator, builtinProfile, ...);

    // Post-process: assign Region (from DAT region or filename "(USA)" code),
    // assign Platform (from DAT database name → Platforms.yaml), promote new
    // Platforms / Regions into the user DB.
    return games;
}
```

### 4.3 Built-in profiles can be **script-driven**

If the YAML profile sets `ScriptGameImport: true`, scanning calls
`importGames.ps1` from the emulator's folder instead of doing
extension/CRC walking. The script receives an `ImportArgs` object with
`ScanDirectory`, `Emulator`, `EmulatorProfile`, `PlayniteApi`,
`ImportedFiles`, `CancelToken` and returns one or many `ScriptScannedGame
{ Path, Serial, Name }` objects.

This is how RPCS3 imports PS3 dumps — it has to read `PARAM.SFO` to learn the
title and serial. From
[`Emulators/RPCS3/importGames.ps1`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Emulators/RPCS3/importGames.ps1):

```powershell
[array]$games = Get-ChildItem -LiteralPath $ImportArgs.ScanDirectory -Recurse |
    Where { $_.Name -eq "ISO.BIN.EDAT" -or $_.Name -eq "EBOOT.BIN" -or $_.Extension -ieq ".iso" }

foreach ($game in $games) {
    if ([System.Linq.Enumerable]::Any($ImportArgs.ImportedFiles, $anyFunc)) { continue }
    $scannedGame = New-Object "Playnite.Emulators.ScriptScannedGame"
    $scannedGame.Path = $game.FullName
    # ... mounts ISO with Mount-DiskImage, walks PS3_GAME/PARAM.SFO,
    # ... fills in $scannedGame.Name and $scannedGame.Serial
    $scannedGame
}
```

The corresponding YAML row sets `ScriptGameImport: true`:

```yaml
Id: rpcs3
Name: RPCS3
Website: 'https://rpcs3.net/'
Profiles:
  - Name: Default
    Platforms: [sony_playstation3]
    ProfileFiles: ['qt\plugins\platforms\qwindows.dll']
    StartupExecutable: ^rpcs3.*\.exe$
    StartupArguments: '"{ImagePath}"'
    ScriptGameImport: true
  - Name: Default QT6
    Platforms: [sony_playstation3]
    ProfileFiles: ['qt6\plugins\platforms\qwindows.dll']
    StartupExecutable: ^rpcs3.*\.exe$
    StartupArguments: '"{ImagePath}"'
    ScriptGameImport: true
```

Note `ProfileFiles` is the disambiguation between the Qt5 and Qt6 RPCS3
builds.

### 4.4 Extension-driven scan (the common case)

For non-script profiles, `ScanDirectoryBase`
([`Scanner.cs`, line ~693](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Scanner.cs))
walks the directory and for each file:

1. Apply `fileExclusions`. (Exclusion strings support four modes — see
   `ParseExclusions`: prefix-less = absolute; `>` = relative to any subdir;
   `?` = regex; `>?` = relative regex.)
2. **Playlist-aware pre-pass**: if the profile lists `cue`, `m3u` or `gdi`,
   each playlist file is processed first and the files it references are
   *removed* from the file list so they don't show up as separate ROMs.
   ```csharp
   if (supportedExtensions.ContainsString("cue", ...))
   {
       foreach (var cueFile in files.Where(a => a.EndsWith(".cue", ...)).ToList())
       {
           processPlayListFile(cueFile,
               (cFile) => CueSheet.GetFileEntries(cFile)
                   .Select(a => Path.Combine(directory, a.Path)).ToList());
       }
   }
   // same for ".m3u" → M3U.GetEntries, and ".gdi" → GdiFile.GetEntries
   ```
3. For each remaining file:
   - Match the extension against `supportedExtensions` (longest-suffix match —
     this is how PICO-8's `.p8.png` works); a single space `" "` matches files
     with no extension.
   - Skip if `Path.GetFullPath(file)` is already in `importedFiles`
     (the dedupe `HashSet<string>` populated from the DB).
   - Decide whether to compute a CRC: skipped for archive types, files
     matching `crcExcludePatterns`, and (optionally) for cloud-stub files
     (`IsFileDataAvailable` checks `FILE_ATTRIBUTE_OFFLINE`,
     `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`, `FILE_ATTRIBUTE_SPARSE_FILE`,
     plus a Google Drive-specific `:user.drive.itemprotostr` ADS check).
   - If the extension is one of `rar/7z/zip/tar/bzip2/gzip/lzip` and
     `scanArchives` is on, expand the archive in memory and CRC each
     supported file inside.
4. Look the file up in matching libretro DAT databases via
   `LookupGameInDb`:
   ```csharp
   foreach (var db in databases)
   {
       db.ClearStatementCache();
       foreach (var crc in crcs)
       {
           datRec = db.GetByCrc(crc).FirstOrDefault();
           if (datRec != null) { datRecSource = db.DatabaseName; break; }
       }
       if (datRec != null) break;

       var fileName = Path.GetFileName(file);
       datRec = db.GetByRomName(fileName).FirstOrDefault()           // exact name
              ?? db.GetByRomNamePartial(fileName).FirstOrDefault()    // XBLA-style names
              ?? db.GetBySerial(Path.GetFileNameWithoutExtension(file)).FirstOrDefault();
       if (datRec != null) { datRecSource = db.DatabaseName; break; }
   }
   ```
   These DBs come from `EmulationDatabase.GetDatabase(supDb,
   PlaynitePaths.EmulationDatabasePath)` — they are SQLite caches built from
   libretro `.dat` files. The `Platforms.yaml` `Databases:` field is the
   bridge: each platform lists its libretro DB names, and `GetEmulationDbs`
   collects them for the platforms supported by the active profile.
5. Build a `ScannedGame { Name, Roms[ScannedRom] }`. With
   `MergeRelatedFiles`:
   ```csharp
   void addRom(ScannedRom rom)
   {
       if (mergeRelatedFiles)
       {
           var existing = resultGames.FirstOrDefault(a => a.Name == rom.Name.SanitizedName);
           if (existing != null) existing.Roms.Add(rom);
           else resultGames.Add(new ScannedGame { Name = rom.Name.SanitizedName,
                                                  Roms  = new ObservableCollection<ScannedRom> { rom } });
       }
       else
       {
           resultGames.Add(new ScannedGame { Name = rom.Name.SanitizedName,
                                              Roms  = new ObservableCollection<ScannedRom> { rom } });
       }
   }
   ```
   The "name" used for grouping is `rom.Name.SanitizedName` from
   `RomName.SanitizeName` (strips `(USA) (Disc 2) [...]`-style brackets etc.).
6. Post-process to assign `Region` (from DAT region, falling back to the
   `(USA)` / `(Eu)` / `(J)` codes embedded in the ROM filename via
   `Emulation.GetRegionByCode`) and `Platform` (DAT database name →
   `Platforms.yaml` row, or — for custom profiles — the profile's
   `Platforms` list).

### 4.5 What gets shown to the user

`Scan` returns `List<ScannedGame>`; the UI presents it as a list with
checkboxes (`Import : bool` per game and per profile in `ScannedEmulator`),
auto-grouped by sanitized name. The user can also right-click → exclude this
file/folder, which appends to the `GameScannerConfig.ExcludedFiles` /
`ExcludedDirectories` list. After confirmation, each `ScannedGame.ToGame()`
is committed into the DB with `IsInstalled = true` and an
`EmulationPlayAction { EmulatorId, EmulatorProfileId, SelectedRomPath }`
auto-attached.

### 4.6 Emulator detection (different from ROM scan!)

`EmulatorScanner.SearchForEmulators` (top of `Scanner.cs`) is what powers the
"Scan folder" wizard step where you pick where your emulators are installed:

```csharp
public static List<ScannedEmulator> SearchForEmulators(string path,
    IList<EmulatorDefinition> definitions, CancellationToken cancelToken)
{
    foreach (var file in new SafeFileEnumerator(path, "*", SearchOption.AllDirectories))
    {
        foreach (var definition in definitions)
        {
            foreach (var defProfile in definition.Profiles)
            {
                var detectionStr = defProfile.InstallationFile
                                   ?? defProfile.StartupExecutable;
                var regex = new Regex(detectionStr, RegexOptions.IgnoreCase);
                if (regex.IsMatch(file.Name))
                {
                    var reqMet = true;
                    if (defProfile.ProfileFiles?.Any() == true)
                    {
                        foreach (var reqFile in defProfile.ProfileFiles)
                        {
                            if (!FileSystem.FileExists(Path.Combine(currentDir, reqFile)))
                                { reqMet = false; break; }
                        }
                    }
                    if (reqMet) { ... add ScannedEmulator with this profile ... }
                }
            }
        }
    }
}
```

Two things happen at once: the regex identifies the binary, and `ProfileFiles`
(if present) confirms the install layout — that's how RPCS3's Qt5 vs Qt6
profiles are kept distinct from each other.

---

## 5. Platforms list

### 5.1 File and loading code

`source/Playnite/Emulation/Platforms.yaml` is a flat list of
`EmulatedPlatform` entries, loaded by
[`Emulation.Platforms`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Emulation.cs):

```csharp
private static string platformsFile =>
    Path.Combine(PlaynitePaths.ProgramPath, "Emulation", "Platforms.yaml");

platforms = Serialization.FromYamlFile<List<EmulatedPlatform>>(platformsFile);
```

`EmulatedPlatform`'s schema is in
`source/PlayniteSDK/Models/Emulator.cs`:

```csharp
public class EmulatedPlatform : IEquatable<EmulatedPlatform>
{
    public ulong IgdbId { get; set; }              // metadata cross-ref
    public string Name { get; set; }
    public string Id { get; set; }                 // stable string e.g. "sony_playstation2"
    public List<string> Databases { get; set; }    // libretro DAT database names
    public List<string> Emulators { get; set; }    // EmulatorDefinition.Id values
}
```

### 5.2 Verbatim sample

```yaml
- Name: Sony PlayStation 2
  Id: sony_playstation2
  IgdbId: 8
  Databases: [Sony - PlayStation 2]
  Emulators: [pcsx2, retroarch]

- Name: Sony PlayStation 3
  Id: sony_playstation3
  IgdbId: 9
  Databases: [Sony - PlayStation 3, Sony - PlayStation 3 (PSN)]
  Emulators: [rpcs3]

- Name: Microsoft Xbox
  Id: xbox
  IgdbId: 11
  Databases: [Microsoft - Xbox]
  Emulators: [cxbx-reloaded, retroarch, xemu]

- Name: Nintendo GameCube
  Id: nintendo_gamecube
  IgdbId: 21
  Databases: [Nintendo - GameCube]
  Emulators: [dolphin, retroarch]
```

(Source: [`Platforms.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Platforms.yaml).)

### 5.3 How it ties in

- **Profile → Platform**: `EmulatorDefinitionProfile.Platforms` holds
  string IDs that must match `EmulatedPlatform.Id`. E.g. PCSX2's profile
  has `Platforms: [sony_playstation2]`.
- **Platform → emulator definitions**: The `Emulators:` list is **only used
  for UI** (e.g. "this platform is supported by the following emulators")
  and for filtering compatible emulators. The launching/scanning code
  doesn't need it; it goes the other direction (profile → platform).
- **Platform → Game (user side)**: `Game.Platforms` is a list of DB
  `Platform` rows. Each has `SpecificationId` which equals
  `EmulatedPlatform.Id`. That `SpecificationId` is the join used in
  `GetCompatibleProfiles` (§1.3).
- **Platform → libretro DBs**: The `Databases:` field tells the scanner
  which libretro `.dat`-derived SQLite caches to query for that platform's
  ROMs.

`Regions.yaml` is built the same way (see
[`Regions.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Regions.yaml)),
e.g.:

```yaml
- Id: usa
  Name: USA
  Codes: [U, NA, USA, US]
  DefaultImport: true
  IgdbId: 2
- Id: japan
  Name: Japan
  Codes: [J, JP, Japan]
  DefaultImport: true
  IgdbId: 5
```

`Codes` is what the filename-based detection matches against ("Soul
Reaver (U).iso" → USA).

---

## 6. Concrete examples — PCSX2, RPCS3, Xemu

| Emulator | Resolved EXE (regex) | Argument template | ROM extensions |
| --- | --- | --- | --- |
| PCSX2 1.x (32-bit) | `^pcsx2\.exe$` | `"{ImagePath}" --nogui --fullboot --fullscreen` | `iso, bin, mdf, nrg, img, gz, cso, chd, m3u` |
| PCSX2 1.x (64-bit) | `^pcsx2x64\.exe$` | `"{ImagePath}" --nogui --fullboot --fullscreen` | same |
| PCSX2-Qt (modern, > 1.7) | `^pcsx2-qt\.exe$` | `-fullscreen -slowboot -- {ImagePath}` | same |
| PCSX2-Qt 64-bit AVX2 | `^pcsx2-qtx64-avx2\.exe$` | `-fullscreen -slowboot -- {ImagePath}` | same |
| RPCS3 (Qt5) | `^rpcs3.*\.exe$`, `ProfileFiles: ['qt\plugins\platforms\qwindows.dll']` | `"{ImagePath}"` (+ `ScriptGameImport: true`) | n/a (script does PS3-specific scan of `EBOOT.BIN`/`ISO.BIN.EDAT`/`.iso`) |
| RPCS3 (Qt6) | `^rpcs3.*\.exe$`, `ProfileFiles: ['qt6\plugins\platforms\qwindows.dll']` | `"{ImagePath}"` (+ `ScriptGameImport: true`) | same |
| Xemu | `^xemu\.exe$` | `-dvd_path "{ImagePath}" -full-screen` | `iso, xiso` |

Verbatim Xemu definition
([`Emulators/Xemu/emulator.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Emulators/Xemu/emulator.yaml)):

```yaml
Id: xemu
Name: Xemu
Website: 'https://xemu.app/'
Profiles:
  - Name: Default
    StartupArguments: '-dvd_path "{ImagePath}" -full-screen'
    Platforms: [xbox]
    ImageExtensions: [iso, xiso]
    StartupExecutable: ^xemu\.exe$
```

So the runtime command line that Playnite assembles for a typical
"Halo (USA).iso" launched with Xemu is:

```text
<InstallDir>\xemu.exe  -dvd_path "C:\Roms\Xbox\Halo (USA).iso" -full-screen
```

For PCSX2-Qt and "Shadow of the Colossus.chd":

```text
<InstallDir>\pcsx2-qt.exe  -fullscreen -slowboot -- C:\Roms\PS2\Shadow of the Colossus.chd
```

Notice that PCSX2-Qt is the only one of the three that does *not* quote
`{ImagePath}` — the template is verbatim, so paths with spaces will fail
unless the user adds quotes. (This is a common cause of "PCSX2 launches but
shows no game" issues.)

For RPCS3 the template is just `"{ImagePath}"`, but `{ImagePath}` is the
absolute path of `EBOOT.BIN` / `ISO.BIN.EDAT` / disc image discovered by
`importGames.ps1` — not a generic ROM file.

A bonus example for context — RetroArch encodes "core to load" right into
the argument template, one profile per core:

```yaml
- Name: Beetle GBA
  StartupArguments: '-L ".\cores\mednafen_gba_libretro.dll" "{ImagePath}"'
  Platforms: [nintendo_gameboyadvance]
  ImageExtensions: [7z, agb, bin, gba, zip]
  ProfileFiles: ['cores\mednafen_gba_libretro.dll']
  StartupExecutable: ^retroarch\.exe$
```

(Source: [`Emulators/RetroArch/emulator.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Emulators/RetroArch/emulator.yaml).)

---

## 7. Pitfalls and design lessons

These are observations worth carrying into the Tauri/Rust port (or
deliberately rejecting).

### 7.1 Things to mirror

1. **Three-tier separation: Definition → InstanceBinding → Profile.**
   `EmulatorDefinition` (immutable, ships with the app, YAML on disk) ↔
   `Emulator` (per-user instance with `InstallDir` + `BuiltInConfigId`) ↔
   `EmulatorProfile` (per-instance binding, two flavours). This is the
   single most important design call. It lets you ship updated
   command-line templates without migrating user data, and lets users
   author one-off profiles without forking your YAML.
2. **One folder per built-in emulator, one `emulator.yaml` inside.** Much
   easier to PR than a monolithic file. Optional sibling scripts
   (`startGame.ps1`, `importGames.ps1`) are loaded by convention. Replace
   PowerShell with a sandboxed JS/Lua/WASM runtime in the port.
3. **Regex `StartupExecutable` instead of literal name.** Lets a single
   profile work across `pcsx2.exe`, `pcsx2x64.exe`, `pcsx2-qt.exe`,
   different platform binaries (`Dolphin.exe` on Windows but `dolphin-emu`
   on Linux/macOS — your port should leverage this).
4. **`ProfileFiles` for disambiguation.** Necessary when the same EXE name
   exists across builds with different runtime requirements (RPCS3 Qt5/Qt6,
   PCSX2-Qt vs PCSX2-classic).
5. **`{ImagePath}` / `{ImageNameNoExt}` / `{ImageName}` / `{EmulatorDir}`
   variable set.** A small, pragmatic, plain-string-replacement system.
   Don't build a full template engine; you'll regret the escaping rules.
6. **Per-platform extension list lives on the profile, not the platform.**
   Even though it looks denormalized, it's correct: PSX through RetroArch
   uses a different extension set than PSX through DuckStation. Keep it.
7. **`Platforms.yaml` with both `IgdbId` and libretro `Databases` names.**
   `IgdbId` is the metadata bridge; `Databases` is the ROM-matching
   bridge. Without both, you can't fully reproduce Playnite's "drop a
   folder, get matched + tagged games" UX.
8. **Region detection from filename codes** (`(U)`, `(J)`, `(E)`, `(USA)`,
   `(Europe)` etc.) — see `Regions.yaml`. The libretro No-Intro filename
   convention is a de-facto standard; supporting it cheaply gives 90% of
   correct region tagging without any DB lookup.
9. **CRC + filename + serial fallback chain.** Try CRC first
   (most accurate), then exact filename, then partial filename, then
   filename-as-serial. This is a robust degradation path.
10. **Multi-disc grouping by sanitized name (`MergeRelatedFiles`).**
    "Final Fantasy IX (Disc 1).bin" + "...(Disc 2).bin" + "...(Disc 3).bin"
    → one game with three `Roms`. Cheap, correct, and what users want.
11. **Playlist-aware pre-pass for `.cue` / `.m3u` / `.gdi`.** Without this
    you'll import every `.bin` chunk as a separate game.
12. **A persisted "already imported" set** keyed by full ROM path
    (`importedFiles : HashSet<string>`). Lets the user re-run the scan
    repeatedly without dupes.
13. **Tracking modes are explicit.** `Process` vs `OriginalProcess` vs
    `Folder` is necessary because launchers like Yuzu, Dolphin, Cemu etc.
    fork detached subprocesses; a single tracking strategy will under-
    or over-track somewhere. Make this configurable per profile.
14. **Path tokens for portability.** `{PlayniteDir}` and `{EmulatorDir}` in
    saved paths (controlled by `ImportWithRelativePaths`) make the whole DB
    movable to a new drive letter. Implement an equivalent
    `{AppDir}`/`{EmulatorDir}` substitution in your save path.
15. **Pre/Post/Exit scripts on every profile.** Many users need this for
    "swap controller config", "kill explorer.exe before launch", etc.
    Even if you start without them, leave the schema slot.

### 7.2 Things to avoid or improve

1. **String concatenation of `args + " " + AdditionalArguments`** is fragile
   when either side has trailing/leading spaces or quoting. Use a
   structured arg list internally (e.g. `Vec<String>`) and only flatten
   when spawning. Tauri/Rust make this trivial with `std::process::Command`.
2. **Plain `string.Replace` for variable substitution** silently breaks
   when a path itself contains `{`, `}`, or one of the variable names. Use
   a token scanner (e.g. `regex::Regex::new(r"\{[A-Za-z]+\}")` with a
   match-table) and reject unknown tokens explicitly so users get a clear
   error.
3. **`StartupExecutable` regex is matched against `relativePath` but
   `relativePath` is computed wrong** in `Emulation.GetExecutable` —
   it does `file.FullName.Replace(Path.GetDirectoryName(file.FullName),
   "")`, which only strips the *immediate* parent. So a regex like
   `^cores\\mednafen.*\.dll$` would never match a nested file. In Rust use
   `pathdiff::diff_paths(file, install_dir)` to get a true relative path.
4. **PowerShell-only scripting** is Windows-centric and a security/audit
   hazard. Replace with a minimally permissioned scripting runtime
   (Deno-style permissioned JS, Rhai, Lua, or even just declarative
   "script kinds" like `paramSfo` for PS3 imports).
5. **The libretro DAT lookup uses SQLNado with a per-call statement cache
   that they admit "should be rewritten"** — see the comment at
   [Scanner.cs#L1071](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Scanner.cs):
   `"This is mostly caused on our side because how ineffiently this whole
   ROM db lookup stuff is implemented"`. Build your DAT cache as a single
   long-lived SQLite (or in-memory `HashMap<crc, DatGame>`) from the start.
6. **`MergeRelatedFiles` matches by sanitized *name only***, with no
   region/version awareness. "Crash Bandicoot (USA)" + "Crash Bandicoot
   (Europe)" both collapse into one game. Add an optional grouping key of
   `(sanitizedName, region)`.
7. **No CHD entries in Playnite's emulation DB** (they exclude `.chd` from
   CRC by default). Your CRC source should ideally support compressed
   formats; otherwise document the limitation up front.
8. **Built-in / Custom split is implemented via string ID prefix
   (`#builtin_` / `#custom_`)** rather than a typed discriminator. A
   tagged enum (`enum ProfileRef { BuiltIn { definition_id, profile_name },
   Custom(Uuid) }`) is simpler in Rust and avoids accidental ID
   collisions.
9. **Scan exclusions use a cute prefix grammar (`>`, `?`, `>?`)** instead
   of a struct. It works but is hard to discover. Prefer a typed
   `ExclusionRule { kind: Absolute|RelativeAny|Regex|RelativeRegex, value }`
   in the schema.
10. **Track regression**: emulator definitions live in the **app
    binary's directory** (`PlaynitePaths.ProgramPath`). That means Playnite
    must ship updates to support new emulators. Plan from day one for a
    user-overridable definitions directory (e.g.
    `<appdata>/emulators/<name>/emulator.yaml`) that takes precedence over
    bundled defs, and a mechanism to fetch updated definitions out-of-band
    (Git, signed bundle, etc.).

---

## Appendix — direct file references

Built-in emulator defs:

- [`source/Playnite/Emulation/Emulators/PCSX2/emulator.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Emulators/PCSX2/emulator.yaml)
- [`source/Playnite/Emulation/Emulators/RPCS3/emulator.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Emulators/RPCS3/emulator.yaml)
- [`source/Playnite/Emulation/Emulators/RPCS3/importGames.ps1`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Emulators/RPCS3/importGames.ps1)
- [`source/Playnite/Emulation/Emulators/Xemu/emulator.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Emulators/Xemu/emulator.yaml)
- [`source/Playnite/Emulation/Emulators/Dolphin/emulator.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Emulators/Dolphin/emulator.yaml)
- [`source/Playnite/Emulation/Emulators/RetroArch/emulator.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Emulators/RetroArch/emulator.yaml)
- [`source/Playnite/Emulation/Platforms.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Platforms.yaml)
- [`source/Playnite/Emulation/Regions.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Regions.yaml)

SDK / model classes:

- [`source/PlayniteSDK/Models/Emulator.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/PlayniteSDK/Models/Emulator.cs) — `Emulator`, `EmulatorProfile`, `BuiltInEmulatorProfile`, `CustomEmulatorProfile`, `EmulatorDefinition`, `EmulatorDefinitionProfile`, `EmulatedPlatform`, `EmulatedRegion`.
- [`source/PlayniteSDK/ExpandableVariables.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/PlayniteSDK/ExpandableVariables.cs) — variable name constants.

Loading + helpers:

- [`source/Playnite/Emulators/Emulation.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Emulation.cs) — YAML loader, `GetPlatform`, `GetDefition`, `GetProfile`, `GetExecutable`.
- [`source/Playnite/Extensions/GameExtensions.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Extensions/GameExtensions.cs) — `Game.ExpandVariables`, `CustomEmulatorProfile.ExpandVariables`, `GetCompatibleProfiles`.

Launch:

- [`source/Playnite/Controllers/GenericGameController.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Controllers/GenericGameController.cs) — `GenericPlayController.StartEmulator`, `StartEmulatorProcess`, tracking modes.

Scanning:

- [`source/Playnite/Emulators/Scanner.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Scanner.cs) — `EmulatorScanner.SearchForEmulators`, `GameScanner.Scan`, `ScanDirectoryBase`, `LookupGameInDb`, exclusion/playlist handling.
- [`source/Playnite/Emulators/DatModels.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/DatModels.cs) — `DatGame` (libretro DAT row).
- [`source/Playnite/Emulators/EmulationDatabase.cs`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/EmulationDatabase.cs) — SQLite cache for DAT files.

User-facing docs:

- [Emulation overview](https://api.playnite.link/docs/manual/features/emulationSupport/emulationSupportOverview.html)
- [Adding new emulators](https://api.playnite.link/docs/manual/features/emulationSupport/addingNewEmulators.html)
- [Adding emulated games](https://playnite.link/docs/manual/features/emulationSupport/addingEmulatedGames.html)
- [Game variables](https://api.playnite.link/docs/manual/advanced/gameVariables.html)
- [`GameScannerConfig` SDK](https://api.playnite.link/docs/api/Playnite.SDK.Models.GameScannerConfig.html)
- [`CustomEmulatorProfile` SDK](https://api.playnite.link/docs/api/Playnite.SDK.Models.CustomEmulatorProfile.html)
- [`BuiltInEmulatorProfile` SDK](https://api.playnite.link/docs/api/Playnite.SDK.Models.BuiltInEmulatorProfile.html)
- [`Emulator` SDK](https://api.playnite.link/docs/api/Playnite.SDK.Models.Emulator.html)
