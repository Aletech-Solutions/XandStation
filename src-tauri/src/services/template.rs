use std::path::Path;

/// Context values for template expansion.
pub struct TemplateContext<'a> {
    /// Full path to the ROM / disc image.
    pub image_path: &'a str,
    /// Directory containing the ROM.
    pub image_dir: &'a str,
    /// Filename of the ROM with extension (e.g. "Ico.iso").
    pub image_name: &'a str,
    /// Filename without extension (e.g. "Ico").
    pub image_name_no_ext: &'a str,
    /// Directory of the emulator executable.
    pub emulator_dir: &'a str,
    /// Same as emulator_dir (Playnite alias).
    pub startup_dir: &'a str,
    /// Game title.
    pub name: &'a str,
}

impl<'a> TemplateContext<'a> {
    /// Build a context from the ROM path, emulator exe path, and game title.
    /// The lifetime binders are on the *output*, so callers should keep the
    /// intermediate Strings alive while the context is in scope.
    pub fn build(
        rom_path: &'a str,
        _emulator_exe: &'a str,
        game_name: &'a str,
        // We pre-compute String intermediates in the caller and pass refs.
        image_dir_buf: &'a str,
        image_name_buf: &'a str,
        image_name_no_ext_buf: &'a str,
        emulator_dir_buf: &'a str,
    ) -> Self {
        TemplateContext {
            image_path: rom_path,
            image_dir: image_dir_buf,
            image_name: image_name_buf,
            image_name_no_ext: image_name_no_ext_buf,
            emulator_dir: emulator_dir_buf,
            startup_dir: emulator_dir_buf,
            name: game_name,
        }
    }
}

/// Expand a Playnite-style argument template string into a `Vec<String>` of
/// individual arguments ready to pass to `Command::args(...)`.
///
/// The template is parsed using a simple shell-like tokeniser that respects
/// single-quoted (`'...'`) and double-quoted (`"..."`) spans so that paths
/// containing spaces survive expansion intact.  Variables (`{ImagePath}` etc.)
/// are substituted *after* tokenisation so the quoted wrapper is stripped and
/// the variable value is used as a single opaque argument token — matching how
/// most emulators expect a path to be passed.
///
/// Example:
/// ```text
/// template = r#"-batch "{ImagePath}""#
/// expanded = ["-batch", "/path/to/my rom.iso"]
/// ```
pub fn expand(template: &str, ctx: &TemplateContext<'_>) -> Vec<String> {
    let tokens = tokenize(template);
    tokens
        .into_iter()
        .map(|tok| substitute(&tok, ctx))
        .filter(|s| !s.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn substitute(token: &str, ctx: &TemplateContext<'_>) -> String {
    token
        .replace("{ImagePath}",       ctx.image_path)
        .replace("{ImageDir}",        ctx.image_dir)
        .replace("{ImageName}",       ctx.image_name)
        .replace("{ImageNameNoExt}",  ctx.image_name_no_ext)
        .replace("{EmulatorDir}",     ctx.emulator_dir)
        .replace("{StartupDir}",      ctx.startup_dir)
        .replace("{Name}",            ctx.name)
}

/// Shell-like tokeniser: splits on unquoted whitespace, strips paired
/// single/double quotes but preserves their content as a single token.
pub fn tokenize(s: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            // Whitespace outside quotes → end of token
            ' ' | '\t' | '\n' | '\r' => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            // Double-quoted span
            '"' => {
                while let Some(qc) = chars.next() {
                    if qc == '"' { break; }
                    if qc == '\\' {
                        if let Some(ec) = chars.next() {
                            current.push(ec);
                        }
                    } else {
                        current.push(qc);
                    }
                }
            }
            // Single-quoted span (no escape processing inside)
            '\'' => {
                while let Some(qc) = chars.next() {
                    if qc == '\'' { break; }
                    current.push(qc);
                }
            }
            // Regular character
            other => current.push(other),
        }
    }

    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

// ---------------------------------------------------------------------------
// Convenience builder for callers that own plain String paths
// ---------------------------------------------------------------------------

/// Convenience wrapper that owns all intermediate path strings and returns
/// the expanded argument vector.
pub fn expand_with_paths(
    template: &str,
    rom_path: &str,
    emulator_exe: &str,
    game_name: &str,
) -> Vec<String> {
    let rom = Path::new(rom_path);
    let image_dir = rom.parent().and_then(|p| p.to_str()).unwrap_or("").to_string();
    let image_name = rom.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    let image_name_no_ext = rom.file_stem().and_then(|n| n.to_str()).unwrap_or("").to_string();

    let exe = Path::new(emulator_exe);
    let emulator_dir = exe.parent().and_then(|p| p.to_str()).unwrap_or("").to_string();

    let ctx = TemplateContext::build(
        rom_path,
        emulator_exe,
        game_name,
        &image_dir,
        &image_name,
        &image_name_no_ext,
        &emulator_dir,
    );
    expand(template, &ctx)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_path_with_spaces() {
        let args = expand_with_paths(
            r#"-batch "{ImagePath}""#,
            r"C:\ROMs\My Game.iso",
            r"C:\Emulators\pcsx2-qt.exe",
            "My Game",
        );
        assert_eq!(args, vec!["-batch", r"C:\ROMs\My Game.iso"]);
    }

    #[test]
    fn multiple_tokens() {
        let args = expand_with_paths(
            r#"-L "cores/mesen.dll" "{ImagePath}""#,
            r"/roms/game.nes",
            r"/usr/bin/retroarch",
            "Game",
        );
        assert_eq!(args, vec!["-L", "cores/mesen.dll", "/roms/game.nes"]);
    }

    #[test]
    fn image_name_no_ext_substitution() {
        let args = expand_with_paths(
            "{ImageNameNoExt}",
            r"/roms/Zelda.z64",
            r"/retroarch",
            "Zelda",
        );
        assert_eq!(args, vec!["Zelda"]);
    }
}
