//! Steam (0.5.0): installs that launch through the Steam client.
//!
//! An install with `steam_app_id` is a Steam install. This module holds what's about Steam
//! itself; the install model is in `db/installs.rs`.
//!
//! Finding installed games: Steam lists its library folders in `libraryfolders.vdf` and
//! keeps one `appmanifest_<appid>.acf` per app in each library's `steamapps` folder. Both
//! are Valve's text KeyValues format (`vdf`). Everything here only reads.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::db::{games, installs, ownership};
use crate::error::{AppError, AppResult};

/// A Steam app ID from what the user typed or what VNDB links to: the number itself,
/// a store or community link (`…/app/812560/…`), or a `steam://rungameid/812560` link.
pub fn parse_app_id(text: &str) -> Option<u32> {
    let t = text.trim();
    let digits = |s: &str| -> Option<u32> {
        let d: String = s.chars().take_while(char::is_ascii_digit).collect();
        // App IDs are positive and fit u32; a longer run of digits isn't one.
        (!d.is_empty() && d.len() <= 10).then(|| d.parse::<u32>().ok()).flatten().filter(|n| *n > 0)
    };
    if t.chars().all(|c| c.is_ascii_digit()) {
        return digits(t);
    }
    let lower = t.to_ascii_lowercase();
    for (host, marker) in [
        ("store.steampowered.com", "/app/"),
        ("steamcommunity.com", "/app/"),
        ("steamdb.info", "/app/"),
        ("steam://", "rungameid/"),
        ("steam://", "run/"),
        ("steam://", "launch/"),
    ] {
        if let Some(h) = lower.find(host) {
            if let Some(m) = lower[h..].find(marker) {
                return digits(&t[h + m + marker.len()..]);
            }
        }
    }
    None
}


/// Arguments for the `steam` command that start an app, with the install's own arguments
/// passed on to the game.
pub fn launch_args(app_id: u32, extra: &[String]) -> Vec<String> {
    let mut out = vec!["-applaunch".to_owned(), app_id.to_string()];
    out.extend(extra.iter().cloned());
    out
}

/// A value in a KeyValues file: text, or a block of keys.
#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Text(String),
    Block(Vec<(String, Vdf)>),
}

impl Vdf {
    /// A key of this block, ignoring case (Steam isn't consistent about it).
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Block(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Vdf::Text(_) => None,
        }
    }
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Vdf::Text(t)) => Some(t),
            _ => None,
        }
    }
    fn items(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Block(items) => items,
            Vdf::Text(_) => &[],
        }
    }
}

/// Files bigger than this aren't Steam's library files; they're skipped unread.
const VDF_MAX: u64 = 4 * 1024 * 1024;
const VDF_MAX_DEPTH: usize = 32;

/// Parses text KeyValues: `"key" "value"` pairs and `"key" { … }` blocks, quoted or bare
/// tokens, `\` escapes in quoted ones, `//` comments. Returns the top-level block.
pub fn parse_vdf(text: &str) -> Result<Vdf, String> {
    enum Tok {
        Text(String),
        Open,
        Close,
    }
    let mut toks = vec![];
    let mut it = text.chars().peekable();
    while let Some(&c) = it.peek() {
        match c {
            c if c.is_whitespace() || c == '\u{feff}' => {
                it.next();
            }
            '/' => {
                it.next();
                if it.peek() == Some(&'/') {
                    for c in it.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                } else {
                    return Err("unexpected '/'".into());
                }
            }
            '{' => {
                it.next();
                toks.push(Tok::Open);
            }
            '}' => {
                it.next();
                toks.push(Tok::Close);
            }
            '"' => {
                it.next();
                let mut s = String::new();
                loop {
                    match it.next() {
                        None => return Err("a quoted text never ends".into()),
                        Some('"') => break,
                        Some('\\') => match it.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => return Err("a quoted text never ends".into()),
                        },
                        Some(other) => s.push(other),
                    }
                }
                toks.push(Tok::Text(s));
            }
            _ => {
                let mut s = String::new();
                while let Some(&c) = it.peek() {
                    if c.is_whitespace() || matches!(c, '{' | '}' | '"') {
                        break;
                    }
                    s.push(c);
                    it.next();
                }
                toks.push(Tok::Text(s));
            }
        }
    }
    // One open block per nesting level; the first is the file itself.
    let mut stack: Vec<(String, Vec<(String, Vdf)>)> = vec![(String::new(), vec![])];
    let mut toks = toks.into_iter();
    while let Some(t) = toks.next() {
        match t {
            Tok::Close => {
                if stack.len() < 2 {
                    return Err("a '}' without its '{'".into());
                }
                let (key, items) = stack.pop().expect("checked");
                stack.last_mut().expect("checked").1.push((key, Vdf::Block(items)));
            }
            Tok::Open => return Err("a '{' without a key".into()),
            Tok::Text(key) => match toks.next() {
                Some(Tok::Text(value)) => stack.last_mut().expect("never empty").1.push((key, Vdf::Text(value))),
                Some(Tok::Open) => {
                    if stack.len() > VDF_MAX_DEPTH {
                        return Err("nested too deep".into());
                    }
                    stack.push((key, vec![]));
                }
                _ => return Err(format!("the key \"{key}\" has no value")),
            },
        }
    }
    if stack.len() != 1 {
        return Err("a '{' is never closed".into());
    }
    Ok(Vdf::Block(stack.pop().expect("checked").1))
}

fn read_vdf(path: &Path) -> Option<Vdf> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > VDF_MAX {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    match parse_vdf(&String::from_utf8_lossy(&bytes)) {
        Ok(v) => Some(v),
        Err(e) => {
            // The file name only: the folder is the user's.
            eprintln!("[choumai] steam: can't read {}: {e}", path.file_name().unwrap_or_default().to_string_lossy());
            None
        }
    }
}

/// An app Steam has in one of its libraries.
#[derive(Debug, Clone, PartialEq)]
pub struct SteamApp {
    pub app_id: u32,
    pub name: String,
    /// `<library>/steamapps/common/<installdir>`
    pub install_dir: PathBuf,
    /// Fully installed (`StateFlags` has 4), not still downloading.
    pub installed: bool,
    /// `win` (Steam runs it with Proton), `lin`, or `oth` when its files don't say
    /// (`guess_platform`).
    pub platform: &'static str,
}

/// Where a native Steam keeps its files. (Flatpak Steam isn't supported.)
pub fn default_roots() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return vec![] };
    [".local/share/Steam", ".steam/steam", ".steam/root", ".steam/debian-installation"].iter().map(|p| home.join(p)).collect()
}

/// Every library folder the Steam installs under `roots` know of (the roots themselves
/// included), each once.
pub fn libraries(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    let mut add = |p: &Path| {
        if let Ok(real) = p.canonicalize() {
            if real.join("steamapps").is_dir() && !out.contains(&real) {
                out.push(real);
            }
        }
    };
    for root in roots {
        add(root);
        for list in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
            let Some(vdf) = read_vdf(&root.join(list)) else { continue };
            let Some(folders) = vdf.get("libraryfolders") else { continue };
            for (key, value) in folders.items() {
                match value {
                    // Today's format: "0" { "path" "/…" … }
                    Vdf::Block(_) => {
                        if let Some(path) = value.text("path") {
                            add(Path::new(path));
                        }
                    }
                    // Before 2021: "1" "/…"
                    Vdf::Text(path) if key.chars().all(|c| c.is_ascii_digit()) => add(Path::new(path)),
                    Vdf::Text(_) => {}
                }
            }
        }
    }
    out
}

/// Steam's own tools sit in the libraries like games do.
fn is_tool(name: &str, install_dir: &Path) -> bool {
    const TOOLS: [&str; 4] = ["Proton", "Steam Linux Runtime", "Steamworks Common", "Steam Controller Configs"];
    TOOLS.iter().any(|t| name.starts_with(t)) || install_dir.join("toolmanifest.vdf").is_file()
}

/// How deep below the game's folder launchers are looked for, and how many entries at most.
const LAUNCHER_DEPTH: usize = 2;
const LAUNCHER_ENTRIES: usize = 4000;

/// What Steam runs a game as, from its files (Steam's own answer is in a binary cache):
/// 1. a Proton prefix for it (`steamapps/compatdata/<appid>`) → `win`;
/// 2. else a Linux launcher in its folder, up to two folders deep (a `.sh`, `.x86_64` or
///    `.x86` file, or an ELF program without an extension) → `lin`, also when an `.exe` sits
///    beside it (Ren'Py and Unity builds ship both);
/// 3. else an `.exe` there → `win` (never started, so no prefix yet);
/// 4. else `oth`.
///
/// Still a guess: a Windows-only game that ships Linux files it doesn't use reads as Linux
/// until Steam has made its prefix.
fn guess_platform(steamapps: &Path, app_id: u32, install_dir: &Path) -> &'static str {
    if steamapps.join("compatdata").join(app_id.to_string()).is_dir() {
        return "win";
    }
    let (mut exe, mut seen) = (false, 0usize);
    let mut level = vec![install_dir.to_path_buf()];
    for _ in 0..=LAUNCHER_DEPTH {
        let mut next = vec![];
        for dir in &level {
            let Ok(entries) = std::fs::read_dir(dir) else { continue };
            for entry in entries.flatten() {
                seen += 1;
                if seen > LAUNCHER_ENTRIES {
                    return if exe { "win" } else { "oth" };
                }
                // Links aren't followed, so the walk stays inside the game's folder.
                let Ok(kind) = entry.file_type() else { continue };
                let path = entry.path();
                if kind.is_dir() {
                    next.push(path);
                } else if kind.is_file() {
                    match path.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).as_deref() {
                        Some("sh" | "x86_64" | "x86") => return "lin",
                        Some("exe") => exe = true,
                        None if is_elf(&path) => return "lin",
                        _ => {}
                    }
                }
            }
        }
        level = next;
    }
    if exe { "win" } else { "oth" }
}

fn is_elf(path: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 4];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok() && magic == *b"\x7fELF"
}

/// The games in these libraries, by name. Tools (Proton, the Steam Linux Runtime, …) are
/// left out; an app in two libraries is listed once, the installed one first.
pub fn apps(libraries: &[PathBuf]) -> Vec<SteamApp> {
    let mut found: BTreeMap<u32, SteamApp> = BTreeMap::new();
    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let Ok(entries) = std::fs::read_dir(&steamapps) else { continue };
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            let Some(id_in_name) = file.strip_prefix("appmanifest_").and_then(|r| r.strip_suffix(".acf")) else { continue };
            let Some(vdf) = read_vdf(&entry.path()) else { continue };
            let Some(state) = vdf.get("AppState") else { continue };
            let Some(app_id) = state.text("appid").and_then(|t| t.parse::<u32>().ok()).filter(|n| *n > 0) else { continue };
            if id_in_name != app_id.to_string() {
                continue;
            }
            // `installdir` is one folder name; anything else isn't followed.
            let dir_name = state.text("installdir").unwrap_or_default();
            if dir_name.is_empty() || dir_name.contains(['/', '\\']) || dir_name == ".." || dir_name == "." {
                continue;
            }
            let install_dir = steamapps.join("common").join(dir_name);
            let name = state.text("name").map(str::trim).filter(|n| !n.is_empty()).unwrap_or(dir_name).to_owned();
            if is_tool(&name, &install_dir) {
                continue;
            }
            let installed = state.text("StateFlags").and_then(|t| t.parse::<u32>().ok()).is_some_and(|f| f & 4 != 0);
            let platform = guess_platform(&steamapps, app_id, &install_dir);
            let app = SteamApp { app_id, name, install_dir, installed, platform };
            match found.get(&app_id) {
                Some(old) if old.installed || !app.installed => {}
                _ => {
                    found.insert(app_id, app);
                }
            }
        }
    }
    let mut out: Vec<SteamApp> = found.into_values().collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// A cached release of a library game that VNDB links to a Steam app.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamMatch {
    pub game_id: i64,
    pub game_title: String,
    pub release_id: String,
    pub release_title: String,
}

/// One row of "Find Steam games…".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamFound {
    pub app_id: u32,
    pub name: String,
    pub install_dir: String,
    pub installed: bool,
    /// `win` when Steam runs it with Proton, `lin`, or `oth` when its files don't say.
    pub platform: String,
    /// The game that already has an active install for this app.
    pub added_game_id: Option<i64>,
    /// Releases of library games that are this app, per VNDB's Steam links.
    pub matches: Vec<SteamMatch>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamScan {
    /// A Steam library was found at all.
    pub steam_found: bool,
    pub apps: Vec<SteamFound>,
}

/// Steam app → releases of library games, from the cached releases' `steam` store links.
/// Patches aren't installs, so they don't match.
fn release_matches(c: &Connection) -> AppResult<BTreeMap<u32, Vec<SteamMatch>>> {
    let mut stmt = c.prepare(
        "SELECT json_extract(j.value, '$.url'), g.id, g.title, r.id, r.title
           FROM vndb_releases r, json_each(r.raw_json, '$.extlinks') j
           JOIN vndb_release_vns rv ON rv.release_id = r.id
           JOIN games g ON g.vndb_id = rv.vn_id
          WHERE json_extract(j.value, '$.name') = 'steam' AND COALESCE(r.patch, 0) = 0
          ORDER BY g.title COLLATE NOCASE, r.released, r.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, Option<String>>(0)?, SteamMatch { game_id: r.get(1)?, game_title: r.get(2)?, release_id: r.get(3)?, release_title: r.get(4)? }))
    })?;
    let mut out: BTreeMap<u32, Vec<SteamMatch>> = BTreeMap::new();
    for row in rows {
        let (url, m) = row?;
        let Some(app_id) = url.as_deref().and_then(parse_app_id) else { continue };
        let list = out.entry(app_id).or_default();
        if !list.contains(&m) {
            list.push(m);
        }
    }
    Ok(out)
}

/// What "Find Steam games…" shows for these apps.
pub fn describe(c: &Connection, apps: &[SteamApp]) -> AppResult<Vec<SteamFound>> {
    let mut matches = release_matches(c)?;
    let mut added: BTreeMap<u32, i64> = BTreeMap::new();
    let mut stmt = c.prepare("SELECT steam_app_id, game_id FROM installs WHERE steam_app_id IS NOT NULL AND archived = 0 ORDER BY id DESC")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)?)))? {
        let (app, game) = row?;
        added.insert(app, game);
    }
    Ok(apps
        .iter()
        .map(|a| SteamFound {
            app_id: a.app_id,
            name: a.name.clone(),
            install_dir: a.install_dir.to_string_lossy().into_owned(),
            installed: a.installed,
            platform: a.platform.into(),
            added_game_id: added.get(&a.app_id).copied(),
            matches: matches.remove(&a.app_id).unwrap_or_default(),
        })
        .collect())
}

/// One app picked in "Find Steam games…".
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamImport {
    pub app_id: u32,
    /// The new game's title when `game_id` is empty.
    pub title: String,
    /// An existing game to add the install to.
    #[serde(default)]
    pub game_id: Option<i64>,
    /// The release to link it to (needs `game_id`).
    #[serde(default)]
    pub release_id: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
}

/// Adds a Steam install per item: linked to its release, or to an existing game, or as a
/// new unmatched game. An app that already has an active install is skipped. Returns the
/// number of installs added. The caller wraps it in a transaction.
pub fn import(c: &Connection, items: &[SteamImport]) -> AppResult<usize> {
    let mut n = 0;
    for it in items {
        if it.app_id == 0 {
            return Err(AppError::msg("That isn't a Steam app ID"));
        }
        let exists: bool = c.query_row("SELECT EXISTS (SELECT 1 FROM installs WHERE steam_app_id = ?1 AND archived = 0)", [it.app_id], |r| r.get(0))?;
        if exists {
            continue;
        }
        let id = match (it.game_id, it.release_id.as_deref()) {
            (Some(g), Some(r)) => ownership::add_release_steam_install(c, g, r, it.app_id)?,
            (Some(g), None) => installs::add_steam(c, g, it.app_id, None)?,
            (None, _) => {
                let title = it.title.trim();
                if title.is_empty() {
                    return Err(AppError::msg("A new game needs a title"));
                }
                let g = games::create(c, title, None)?;
                installs::add_steam(c, g, it.app_id, None)?
            }
        };
        if let Some(p) = it.platform.as_deref().filter(|p| matches!(*p, "win" | "lin" | "mac" | "oth")) {
            c.execute("UPDATE installs SET platform = ?2 WHERE id = ?1", rusqlite::params![id, p])?;
        }
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    const MANIFEST: &str = "\"AppState\"\n{\n\t\"appid\"\t\t\"{ID}\"\n\t\"Universe\"\t\t\"1\"\n\t\"name\"\t\t\"{NAME}\"\n\t\"StateFlags\"\t\t\"{FLAGS}\"\n\t\"installdir\"\t\t\"{DIR}\"\n\t\"InstalledDepots\"\n\t{\n\t\t\"1\"\n\t\t{\n\t\t\t\"manifest\"\t\t\"5\"\n\t\t}\n\t}\n}\n";

    fn manifest(lib: &Path, id: u32, name: &str, flags: u32, dir: &str) {
        let steamapps = lib.join("steamapps");
        std::fs::create_dir_all(steamapps.join("common").join(dir)).unwrap();
        let text = MANIFEST.replace("{ID}", &id.to_string()).replace("{NAME}", name).replace("{FLAGS}", &flags.to_string()).replace("{DIR}", dir);
        std::fs::write(steamapps.join(format!("appmanifest_{id}.acf")), text).unwrap();
    }

    #[test]
    fn vdf_blocks_escapes_comments_and_errors() {
        let v = parse_vdf("// a comment\n\"Root\"\n{\n\t\"Path\"\t\t\"C:\\\\Games\\\\A \\\"B\\\"\"\n\tbare 12 // trailing\n\t\"empty\" \"\"\n\t\"Inner\" { \"k\" \"v\" \"k\" \"second\" }\n}\n").unwrap();
        let root = v.get("root").expect("keys ignore case");
        assert_eq!(root.text("path"), Some("C:\\Games\\A \"B\""));
        assert_eq!(root.text("bare"), Some("12"));
        assert_eq!(root.text("empty"), Some(""));
        assert_eq!(root.get("Inner").unwrap().text("k"), Some("v"), "the first of a repeated key");
        assert_eq!(root.text("Inner"), None, "a block isn't text");
        assert_eq!(parse_vdf("").unwrap(), Vdf::Block(vec![]));
        for bad in ["\"a\"", "\"a\" {", "}", "{ }", "\"a\" \"b", "\"a\" }", "a / b"] {
            assert!(parse_vdf(bad).is_err(), "{bad}");
        }
        let deep = "\"a\" {".repeat(200) + &"}".repeat(200);
        assert!(parse_vdf(&deep).is_err(), "nesting is limited");
    }

    #[test]
    fn libraries_come_from_both_list_formats_once() {
        let d = tempfile::tempdir().unwrap();
        let (root, second, old, gone) = (d.path().join("Steam"), d.path().join("disk2/SteamLibrary"), d.path().join("old lib"), d.path().join("unplugged"));
        for lib in [&root, &second, &old] {
            std::fs::create_dir_all(lib.join("steamapps")).unwrap();
        }
        std::fs::create_dir_all(root.join("config")).unwrap();
        std::fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t\t\"apps\" {{ \"10\" \"0\" }}\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"2\" {{ \"path\" \"{}\" }}\n}}\n", root.display(), second.display(), gone.display()),
        )
        .unwrap();
        // The format before 2021, with other keys beside the numbered ones.
        std::fs::write(root.join("config/libraryfolders.vdf"), format!("\"LibraryFolders\"\n{{\n\t\"TimeNextStatsReport\"\t\"123\"\n\t\"1\"\t\"{}\"\n}}\n", old.display())).unwrap();
        // The same Steam reached through a link (like ~/.steam/steam).
        std::os::unix::fs::symlink(&root, d.path().join("link")).unwrap();
        let found = libraries(&[d.path().join("link"), root.clone(), d.path().join("no steam here")]);
        let real = |p: &Path| p.canonicalize().unwrap();
        assert_eq!(found, vec![real(&root), real(&second), real(&old)], "each once; the unplugged one left out");
        assert!(libraries(&[d.path().join("no steam here")]).is_empty());
    }

    #[test]
    fn apps_are_games_only_and_say_if_installed() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        manifest(&a, 812560, "Paper Lanterns: Steam Edition", 4, "Paper Lanterns Steam Edition");
        std::fs::create_dir_all(a.join("steamapps/compatdata/812560")).unwrap();
        manifest(&a, 427980, "amber harbor", 1026, "Amber Harbor");
        manifest(&a, 2805730, "Proton 10.0 (Beta)", 4, "Proton 10.0 (Beta)");
        manifest(&a, 1628350, "Steam Linux Runtime 3.0 (sniper)", 4, "SteamLinuxRuntime_sniper");
        // A tool by its manifest, whatever it's called.
        manifest(&a, 961940, "Some Compat Layer", 4, "Layer");
        std::fs::write(a.join("steamapps/common/Layer/toolmanifest.vdf"), "\"manifest\" { \"version\" \"2\" }").unwrap();
        // Not usable: a broken file, an ID that isn't the file's, a path as the folder.
        std::fs::write(a.join("steamapps/appmanifest_5.acf"), "\"AppState\" {").unwrap();
        manifest(&a, 6, "Renamed", 4, "Renamed");
        std::fs::rename(a.join("steamapps/appmanifest_6.acf"), a.join("steamapps/appmanifest_7.acf")).unwrap();
        manifest(&a, 8, "Escaper", 4, "x");
        let text = std::fs::read_to_string(a.join("steamapps/appmanifest_8.acf")).unwrap().replace("\"x\"", "\"../../..\"");
        std::fs::write(a.join("steamapps/appmanifest_8.acf"), text).unwrap();
        // The same app in a second library, installed there.
        manifest(&b, 427980, "Amber Harbor", 4, "Amber Harbor");
        manifest(&b, 628730, "Zenith", 6, "Zenith");

        let found = apps(&[a.clone(), b.clone(), d.path().join("missing")]);
        let brief: Vec<(u32, &str, bool, &str)> = found.iter().map(|x| (x.app_id, x.name.as_str(), x.installed, x.platform)).collect();
        assert_eq!(brief, [(427980, "Amber Harbor", true, "oth"), (812560, "Paper Lanterns: Steam Edition", true, "win"), (628730, "Zenith", true, "oth")]);
        assert_eq!(found[0].install_dir, b.join("steamapps/common/Amber Harbor"));
        // Still downloading everywhere: listed, not installed.
        std::fs::remove_file(b.join("steamapps/appmanifest_427980.acf")).unwrap();
        assert_eq!(apps(&[a, b])[0], SteamApp { app_id: 427980, name: "amber harbor".into(), install_dir: d.path().join("a/steamapps/common/Amber Harbor"), installed: false, platform: "oth" });
    }

    /// The three layouts found on the user's laptop (2026-12-23), with invented names: a
    /// Windows game that was never started (no prefix yet), a Ren'Py game with an .exe
    /// beside its .sh, and a Windows game whose programs sit two folders down.
    #[test]
    fn platform_guess_reads_the_launchers_in_the_games_folder() {
        let d = tempfile::tempdir().unwrap();
        let steamapps = d.path().join("steamapps");
        let game = |name: &str, files: &[(&str, &[u8])]| {
            let dir = steamapps.join("common").join(name);
            for (file, bytes) in files {
                let path = dir.join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, bytes).unwrap();
            }
            std::fs::create_dir_all(&dir).unwrap();
            dir
        };
        let guess = |id: u32, dir: &Path| guess_platform(&steamapps, id, dir);
        let never_started = game("WinterVN", &[("winter.exe", b"MZ"), ("text.xml", b"<x/>"), ("sound/a.ogg", b"Ogg")]);
        assert_eq!(guess(1, &never_started), "win", "an .exe and nothing for Linux");
        let renpy = game("Sky Maze", &[("Sky_Maze.exe", b"MZ"), ("Sky_Maze.sh", b"#!/bin/sh\n"), ("Sky_Maze.py", b"x"), ("lib/linux-x86_64/Sky_Maze", b"\x7fELF\x02")]);
        assert_eq!(guess(2, &renpy), "lin", "a Linux launcher wins over the .exe beside it");
        let deep = game("Deep", &[("bin/win64/Game.EXE", b"MZ"), ("readme.txt", b"hi")]);
        assert_eq!(guess(3, &deep), "win", "two folders down, any case");
        let elf_only = game("Elf", &[("data/pack.bin", b"\x7fELF"), ("bin/game", b"\x7fELF\x02\x01")]);
        assert_eq!(guess(4, &elf_only), "lin", "an ELF program without an extension");
        let unity = game("Unity", &[("Game.x86_64", b"\x7fELF"), ("UnityCrashHandler64.exe", b"MZ")]);
        assert_eq!(guess(5, &unity), "lin");
        // Not launchers: a library, a data file that happens to start like ELF with an extension,
        // an .exe too deep, an empty or missing folder.
        let nothing = game("Nothing", &[("lib/libfoo.so", b"\x7fELF"), ("a/b/c/too_deep.exe", b"MZ"), ("notes", b"hi")]);
        assert_eq!(guess(6, &nothing), "oth");
        assert_eq!(guess(7, &game("Empty", &[])), "oth");
        assert_eq!(guess(8, &steamapps.join("common/Not downloaded")), "oth");
        // A link out of the folder isn't followed.
        let linked = game("Linked", &[("data.txt", b"x")]);
        std::os::unix::fs::symlink(&renpy, linked.join("other")).unwrap();
        assert_eq!(guess(9, &linked), "oth");
        // Steam's prefix settles it, whatever the folder holds.
        std::fs::create_dir_all(steamapps.join("compatdata/2")).unwrap();
        assert_eq!(guess(2, &renpy), "win");
    }

    /// A library with one VN whose releases carry Steam links (invented).
    fn library() -> (Db, i64) {
        let db = Db::open_in_memory();
        let g = db
            .with(|c| {
                let g = games::create(c, "Paper Lanterns", None)?;
                games::create(c, "Unmatched", None)?;
                c.execute("UPDATE games SET vndb_id = 'v900' WHERE id = ?1", [g])?;
                let rel = |id: &str, title: &str, patch: i64, links: &str| {
                    c.execute(
                        "INSERT INTO vndb_releases (id, title, released, patch, raw_json, fetched_at) VALUES (?1, ?2, '2020-01-01', ?3, ?4, 'x')",
                        rusqlite::params![id, title, patch, serde_json::json!({ "id": id, "title": title, "extlinks": serde_json::from_str::<serde_json::Value>(links).unwrap() }).to_string()],
                    )
                    .unwrap();
                    c.execute("INSERT INTO vndb_release_vns (release_id, vn_id, rtype) VALUES (?1, 'v900', 'complete')", [id]).unwrap();
                };
                let steam = "[{\"name\":\"website\",\"label\":\"Official website\",\"url\":\"https://example.com/app/5\"},{\"name\":\"steam\",\"label\":\"Steam\",\"url\":\"https://store.steampowered.com/app/812560\"}]";
                rel("r1", "Paper Lanterns (JP)", 0, "[]");
                rel("r2", "Paper Lanterns: Steam Edition", 0, steam);
                rel("r3", "Paper Lanterns: Steam Edition (Chinese)", 0, steam);
                rel("r4", "Paper Lanterns Steam patch", 1, steam);
                // A release of a VN that isn't in the library.
                c.execute("INSERT INTO vndb_releases (id, title, raw_json, fetched_at) VALUES ('r9', 'Elsewhere', '{\"extlinks\":[{\"name\":\"steam\",\"url\":\"https://store.steampowered.com/app/427980\"}]}', 'x')", [])?;
                c.execute("INSERT INTO vndb_release_vns (release_id, vn_id, rtype) VALUES ('r9', 'v901', 'complete')", [])?;
                Ok(g)
            })
            .unwrap();
        (db, g)
    }

    fn app(app_id: u32, name: &str, proton: bool) -> SteamApp {
        SteamApp { app_id, name: name.into(), install_dir: PathBuf::from("/lib/steamapps/common").join(name), installed: true, platform: if proton { "win" } else { "lin" } }
    }

    #[test]
    fn found_apps_match_library_releases_by_their_steam_link() {
        let (db, g) = library();
        db.with(|c| {
            let found = describe(c, &[app(812560, "Paper Lanterns: Steam Edition", true), app(427980, "Amber Harbor", false)])?;
            let ids: Vec<&str> = found[0].matches.iter().map(|m| m.release_id.as_str()).collect();
            assert_eq!(ids, ["r2", "r3"], "both releases sold as this app; not the patch, not the website link");
            assert_eq!((found[0].matches[0].game_id, found[0].matches[0].game_title.as_str(), found[0].platform.as_str()), (g, "Paper Lanterns", "win"));
            assert!(found[1].matches.is_empty(), "its VN isn't in the library");
            assert_eq!((found[1].platform.as_str(), found[1].added_game_id), ("lin", None));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn import_links_adds_or_creates_and_never_twice() {
        let (db, g) = library();
        db.with(|c| {
            let item = |app_id: u32, title: &str, game_id: Option<i64>, release_id: Option<&str>, platform: &str| SteamImport {
                app_id,
                title: title.into(),
                game_id,
                release_id: release_id.map(str::to_owned),
                platform: Some(platform.into()),
            };
            let items = [item(812560, "ignored", Some(g), Some("r2"), "win"), item(427980, " Amber Harbor ", None, None, "lin"), item(628730, "x", Some(g), None, "nonsense")];
            assert_eq!(import(c, &items)?, 3);
            let of_game = installs::list_for_game(c, g)?;
            let linked = of_game.iter().find(|i| i.steam_app_id == Some(812560)).unwrap();
            assert_eq!((linked.release_id.as_deref(), linked.name.as_str(), linked.platform.as_str()), (Some("r2"), "Paper Lanterns: Steam Edition", "win"));
            let plain = of_game.iter().find(|i| i.steam_app_id == Some(628730)).unwrap();
            assert_eq!((plain.release_id.as_deref(), plain.name.as_str(), plain.platform.as_str()), (None, "Steam", "oth"), "an unknown platform is left as it was");
            let new_game: (i64, String, Option<String>) = c.query_row(
                "SELECT g.id, g.title, g.vndb_id FROM games g JOIN installs i ON i.game_id = g.id WHERE i.steam_app_id = 427980",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            assert_eq!((new_game.1.as_str(), new_game.2), ("Amber Harbor", None), "a new unmatched game, title trimmed");
            // Again: nothing new, and the scan says where each one is.
            assert_eq!(import(c, &items)?, 0);
            let found = describe(c, &[app(812560, "a", true), app(427980, "b", false)])?;
            assert_eq!((found[0].added_game_id, found[1].added_game_id), (Some(g), Some(new_game.0)));
            // An archived install doesn't count as added.
            c.execute("UPDATE installs SET archived = 1 WHERE steam_app_id = 812560", [])?;
            assert_eq!(describe(c, &[app(812560, "a", true)])?[0].added_game_id, None);
            assert_eq!(import(c, &items[..1])?, 1);
            assert!(import(c, &[item(5, "  ", None, None, "lin")]).is_err(), "a new game needs a title");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn app_ids_from_numbers_and_links() {
        assert_eq!(parse_app_id("812560"), Some(812560));
        assert_eq!(parse_app_id("  427980 "), Some(427980));
        assert_eq!(parse_app_id("https://store.steampowered.com/app/812560/CROSSCHANNEL_Steam_Edition/"), Some(812560));
        assert_eq!(parse_app_id("https://store.steampowered.com/app/812560"), Some(812560));
        assert_eq!(parse_app_id("http://steamcommunity.com/app/427980?l=english"), Some(427980));
        assert_eq!(parse_app_id("https://steamdb.info/app/628730/"), Some(628730));
        assert_eq!(parse_app_id("steam://rungameid/812560"), Some(812560));
        assert_eq!(parse_app_id("steam://run/812560//"), Some(812560));
        // Not app IDs.
        for bad in ["", "0", "-5", "abc", "12 34", "99999999999", "https://example.com/app/812560", "https://store.steampowered.com/sub/1234", "v812560"] {
            assert_eq!(parse_app_id(bad), None, "{bad}");
        }
    }

    /// What this computer's own Steam has: `cargo test this_computers_steam -- --ignored --nocapture`.
    /// Only reads, and prints app IDs, names and flags.
    #[test]
    #[ignore]
    fn this_computers_steam() {
        let libs = libraries(&default_roots());
        println!("{} library folder(s)", libs.len());
        for a in apps(&libs) {
            println!("{:>8}  installed={:<5} platform={} {}", a.app_id, a.installed, a.platform, a.name);
        }
    }
}
