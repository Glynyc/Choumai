use std::path::{Path, PathBuf};

/// Current time as an RFC 3339 UTC string with second precision, e.g. `2026-11-28T16:00:00Z`.
/// Lexicographic order matches chronological order, which the SQL relies on.
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Looks an executable up on `$PATH`, like `which`.
pub fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    // Windows: `foo` also finds `foo.exe`.
    let names: Vec<String> = if cfg!(windows) && Path::new(name).extension().is_none() {
        vec![name.to_owned(), format!("{name}.exe")]
    } else {
        vec![name.to_owned()]
    };
    std::env::split_paths(&path)
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|p| is_executable(p))
}

/// Like `find_in_path`, but also looks in the usual install locations an app
/// started from the desktop may not have on its PATH (`/usr/local/bin`, `~/.local/bin`):
/// umu-launcher is often installed there as a zipapp.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    find_in_path(name).or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        [Some(PathBuf::from("/usr/local/bin")), Some(PathBuf::from("/usr/bin")), home.map(|h| h.join(".local/bin"))]
            .into_iter()
            .flatten()
            .map(|d| d.join(name))
            .find(|p| is_executable(p))
    })
}

#[cfg(unix)]
fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(p: &Path) -> bool {
    p.is_file()
}

/// English name for a VNDB language code (common ones; others fall back to the code).
pub fn language_name(code: &str) -> String {
    let name = match code {
        "ja" => "Japanese",
        "en" => "English",
        "zh" | "zh-Hans" => "Chinese (simplified)",
        "zh-Hant" => "Chinese (traditional)",
        "ko" => "Korean",
        "es" => "Spanish",
        "de" => "German",
        "fr" => "French",
        "ru" => "Russian",
        "pt-br" => "Portuguese (Brazil)",
        "pt-pt" => "Portuguese",
        "it" => "Italian",
        "pl" => "Polish",
        "vi" => "Vietnamese",
        "id" => "Indonesian",
        "th" => "Thai",
        "uk" => "Ukrainian",
        "tr" => "Turkish",
        "ar" => "Arabic",
        _ => return code.to_owned(),
    };
    name.to_owned()
}

/// Display name for a VNDB platform code.
pub fn platform_name(code: &str) -> String {
    let name = match code {
        "win" => "Windows",
        "lin" => "Linux",
        "mac" => "macOS",
        "web" => "Web",
        "and" => "Android",
        "ios" => "iOS",
        "swi" => "Switch",
        "ps4" => "PS4",
        "ps5" => "PS5",
        "psv" => "PS Vita",
        "psp" => "PSP",
        "ps3" => "PS3",
        "ps2" => "PS2",
        "ps1" => "PlayStation",
        "xb1" => "Xbox One",
        "xxs" => "Xbox Series",
        "xb3" => "Xbox 360",
        "nds" => "Nintendo DS",
        "n3d" => "Nintendo 3DS",
        "dvd" => "DVD player",
        "dos" => "DOS",
        "p98" => "PC-98",
        "drc" => "Dreamcast",
        "sat" => "Saturn",
        _ => return code.to_owned(),
    };
    name.to_owned()
}
