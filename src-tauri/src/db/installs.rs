use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::util::now;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallInfo {
    pub id: i64,
    pub game_id: i64,
    pub name: String,
    pub release_id: Option<String>,
    pub exe_path: String,
    pub working_dir: String,
    pub launch_args: String,
    pub runner: String,
    /// `None` = shared prefix.
    pub prefix_path: Option<String>,
    pub proton_path: Option<String>,
    pub japanese_locale: bool,
    pub env: BTreeMap<String, String>,
    pub extra_args: String,
    pub archived: bool,
    pub date_added: String,
    /// VNDB platform code the install is built for: `win`, `lin`, `mac` or `oth`.
    pub platform: String,
    /// Set for an install that launches through Steam (0.5.0): Steam starts the game, so the
    /// executable and the runner settings aren't used (and the executable may be empty).
    pub steam_app_id: Option<u32>,
    /// The launcher isn't found on this computer (e.g. a library brought over from Linux):
    /// shown as "Missing", fixed with Edit install or Settings → Fix install paths. Never
    /// set for a Steam install.
    pub exe_missing: bool,
    pub playtime_s: i64,
    pub last_played: Option<String>,
    pub play_count: i64,
    /// The linked release, if it's in the VNDB cache.
    pub release: Option<super::vndb_read::ReleaseBrief>,
    /// Patch releases applied to this install.
    pub patches: Vec<PatchBrief>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchBrief {
    pub id: String,
    pub title: String,
}

/// Fills in the linked release and applied patches.
fn enrich(conn: &Connection, mut i: InstallInfo) -> AppResult<InstallInfo> {
    if let Some(rid) = &i.release_id {
        i.release = super::vndb_read::release_brief(conn, rid)?;
    }
    let mut stmt = conn.prepare(
        "SELECT p.patch_release_id, COALESCE(r.title, p.patch_release_id) FROM install_patches p
         LEFT JOIN vndb_releases r ON r.id = p.patch_release_id WHERE p.install_id = ?1 ORDER BY r.released, p.patch_release_id",
    )?;
    i.patches = stmt.query_map([i.id], |r| Ok(PatchBrief { id: r.get(0)?, title: r.get(1)? }))?.collect::<Result<_, _>>()?;
    Ok(i)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewInstall {
    pub exe_path: String,
    /// Defaults to the exe's folder name.
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PrefixMode {
    Shared,
    /// `<data>/prefixes/install-<id>`, created on first launch.
    Separate,
    /// A path the user picked (`InstallUpdate::prefix_path`).
    Custom,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallUpdate {
    pub name: String,
    pub exe_path: String,
    pub working_dir: String,
    #[serde(default)]
    pub launch_args: String,
    pub runner: String,
    pub prefix_mode: PrefixMode,
    pub japanese_locale: bool,
    /// `None` keeps the current platform, or re-detects it when the executable changed.
    #[serde(default)]
    pub platform: Option<String>,
    /// Required for `PrefixMode::Custom`; ignored otherwise.
    #[serde(default)]
    pub prefix_path: Option<String>,
    /// umu only: `PROTONPATH`. `None` keeps it; `Some("")` resets to the default (GE-Proton).
    #[serde(default)]
    pub proton_path: Option<String>,
    /// `None` keeps the install's environment variables.
    #[serde(default)]
    pub env: Option<BTreeMap<String, String>>,
    /// Wrapper command put in front of the launch (e.g. `gamemoderun`). `None` keeps it.
    #[serde(default)]
    pub extra_args: Option<String>,
    /// Steam app ID, as typed: a number or a store link (`steam::parse_app_id`). `None` keeps
    /// it; `Some("")` makes it a normal install again (it then needs an executable).
    #[serde(default)]
    pub steam_app: Option<String>,
}

pub const PLATFORMS: &[&str] = &["win", "lin", "mac", "oth"];

/// The platform a launcher is built for: by extension, else by the file's first bytes
/// (ELF or a `#!` script → Linux, MZ → Windows, Mach-O → macOS).
pub fn detect_platform(exe: &Path) -> &'static str {
    let ext = exe.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "exe" | "bat" | "msi" | "lnk" | "com" | "cmd" => return "win",
        "sh" | "x86" | "x86_64" | "appimage" | "run" => return "lin",
        "app" | "command" | "dmg" => return "mac",
        _ => {}
    }
    let mut head = [0u8; 4];
    let n = std::fs::File::open(exe).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    match &head[..n] {
        [0x7f, b'E', b'L', b'F'] => "lin",
        [b'#', b'!', ..] => "lin",
        [b'M', b'Z', ..] => "win",
        [0xfe, 0xed, 0xfa, 0xce | 0xcf] | [0xce | 0xcf, 0xfa, 0xed, 0xfe] | [0xca, 0xfe, 0xba, 0xbe] => "mac",
        _ => "oth",
    }
}

const SELECT_SQL: &str = "
SELECT i.id, i.game_id, i.name, i.release_id, i.exe_path, i.working_dir, i.launch_args, i.runner,
       i.prefix_path, i.proton_path, i.japanese_locale, i.env_json, i.extra_args, i.archived, i.date_added,
       i.platform, COALESCE(SUM(s.duration_s), 0), MAX(s.started_at), COUNT(s.id), i.steam_app_id
FROM installs i
LEFT JOIN sessions s ON s.install_id = i.id AND s.status IN ('ok', 'recovered')";

fn from_row(r: &Row) -> rusqlite::Result<InstallInfo> {
    let env_json: String = r.get(11)?;
    let exe_path: String = r.get(4)?;
    let steam_app_id: Option<u32> = r.get(19)?;
    Ok(InstallInfo {
        exe_missing: steam_app_id.is_none() && !Path::new(&exe_path).is_file(),
        steam_app_id,
        id: r.get(0)?,
        game_id: r.get(1)?,
        name: r.get(2)?,
        release_id: r.get(3)?,
        exe_path,
        working_dir: r.get(5)?,
        launch_args: r.get(6)?,
        runner: r.get(7)?,
        prefix_path: r.get(8)?,
        proton_path: r.get(9)?,
        japanese_locale: r.get(10)?,
        env: serde_json::from_str(&env_json).unwrap_or_default(),
        extra_args: r.get(12)?,
        archived: r.get(13)?,
        date_added: r.get(14)?,
        platform: r.get(15)?,
        playtime_s: r.get(16)?,
        last_played: r.get(17)?,
        play_count: r.get(18)?,
        release: None,
        patches: vec![],
    })
}

/// Active installs first (oldest first), then archived ones.
pub fn list_for_game(conn: &Connection, game_id: i64) -> AppResult<Vec<InstallInfo>> {
    let mut stmt =
        conn.prepare(&format!("{SELECT_SQL} WHERE i.game_id = ?1 GROUP BY i.id ORDER BY i.archived, i.date_added, i.id"))?;
    let rows: Vec<InstallInfo> = stmt.query_map([game_id], from_row)?.collect::<Result<_, _>>()?;
    rows.into_iter().map(|i| enrich(conn, i)).collect()
}

pub fn get(conn: &Connection, id: i64) -> AppResult<InstallInfo> {
    let i = conn
        .query_row(&format!("{SELECT_SQL} WHERE i.id = ?1 GROUP BY i.id"), [id], from_row)
        .optional()?
        .ok_or_else(|| AppError::msg(format!("Install {id} not found")))?;
    enrich(conn, i)
}

/// Which install the Launching selector starts on: the default if it's still
/// active, else the last one picked, else the first active one.
pub fn select_initial(default: Option<i64>, last: Option<i64>, installs: &[InstallInfo]) -> Option<i64> {
    let active = |id: i64| installs.iter().any(|i| i.id == id && !i.archived);
    default
        .filter(|&id| active(id))
        .or(last.filter(|&id| active(id)))
        .or_else(|| installs.iter().find(|i| !i.archived).map(|i| i.id))
}

/// `base`, or `base (2)`, `base (3)`… if an active install of the game already uses it.
/// (Phase 3 swaps the numeric suffix for language · platform · publisher where a release is linked.)
pub fn unique_name(existing: &[&str], base: &str) -> String {
    let taken = |n: &str| existing.iter().any(|e| e.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.to_owned();
    }
    (2..).map(|n| format!("{base} ({n})")).find(|n| !taken(n)).expect("unbounded")
}

/// The exe's folder name, falling back to the file name without extension.
pub fn default_name(exe: &Path) -> String {
    exe.parent()
        .and_then(|p| p.file_name())
        .or_else(|| exe.file_stem())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Install".into())
}

/// `umu` (or `wine` without umu-launcher) for Windows executables on Linux, else `native`.
pub fn default_runner(exe: &Path) -> &'static str {
    let is_windows_exe = exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("bat"));
    if !is_windows_exe {
        "native"
    } else if crate::util::find_tool("umu-run").is_some() {
        "umu"
    } else {
        "wine"
    }
}

pub fn active_names(conn: &Connection, game_id: i64, except: Option<i64>) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare("SELECT name FROM installs WHERE game_id = ?1 AND archived = 0 AND id IS NOT ?2")?;
    let rows = stmt.query_map(params![game_id, except], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn add(conn: &Connection, game_id: i64, new: &NewInstall) -> AppResult<i64> {
    let exe = Path::new(new.exe_path.trim());
    if exe.as_os_str().is_empty() {
        return Err(AppError::msg("Pick an executable for this install"));
    }
    let base = new.name.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| default_name(exe));
    let names = active_names(conn, game_id, None)?;
    let name = unique_name(&names.iter().map(String::as_str).collect::<Vec<_>>(), &base);
    let working_dir = exe.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    conn.execute(
        "INSERT INTO installs (game_id, name, exe_path, working_dir, runner, platform, date_added)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![game_id, name, exe.to_string_lossy(), working_dir, default_runner(exe), detect_platform(exe), now()],
    )?;
    let id = conn.last_insert_rowid();
    touch_game(conn, game_id)?;
    Ok(id)
}

/// A new install that launches through Steam (0.5.0). It has no executable; `name` defaults
/// to "Steam". The platform starts as `oth` (Steam decides whether Proton runs it) and can be
/// set in Edit install.
pub fn add_steam(conn: &Connection, game_id: i64, app_id: u32, name: Option<&str>) -> AppResult<i64> {
    if app_id == 0 {
        return Err(AppError::msg("That isn't a Steam app ID"));
    }
    let base = name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Steam");
    let names = active_names(conn, game_id, None)?;
    let name = unique_name(&names.iter().map(String::as_str).collect::<Vec<_>>(), base);
    conn.execute(
        "INSERT INTO installs (game_id, name, exe_path, working_dir, runner, platform, date_added, steam_app_id)
         VALUES (?1, ?2, '', '', 'native', 'oth', ?3, ?4)",
        params![game_id, name, now(), app_id],
    )?;
    let id = conn.last_insert_rowid();
    touch_game(conn, game_id)?;
    Ok(id)
}

/// `prefixes_dir` is `<data>/prefixes`; a separate prefix lives at `<prefixes_dir>/install-<id>`.
pub fn update(conn: &Connection, id: i64, u: &InstallUpdate, prefixes_dir: &Path) -> AppResult<()> {
    let current = get(conn, id)?;
    let name = u.name.trim();
    if name.is_empty() {
        return Err(AppError::msg("An install needs a name"));
    }
    let steam_app = match u.steam_app.as_deref().map(str::trim) {
        None => current.steam_app_id,
        Some("") => None,
        Some(text) => Some(
            crate::steam::parse_app_id(text)
                .ok_or_else(|| AppError::msg("That isn't a Steam app ID. Enter the number, or the game's Steam store link."))?,
        ),
    };
    if u.exe_path.trim().is_empty() && steam_app.is_none() {
        return Err(AppError::msg("An install needs an executable"));
    }
    if !matches!(u.runner.as_str(), "native" | "wine" | "umu") {
        return Err(AppError::msg(format!("Unknown runner: {}", u.runner)));
    }
    let platform = match u.platform.as_deref() {
        Some(p) if PLATFORMS.contains(&p) => p.to_owned(),
        Some(p) => return Err(AppError::msg(format!("Unknown platform: {p}"))),
        None if u.exe_path.trim() != current.exe_path => detect_platform(Path::new(u.exe_path.trim())).to_owned(),
        None => current.platform.clone(),
    };
    let own_prefix = prefixes_dir.join(format!("install-{id}")).to_string_lossy().into_owned();
    let prefix = match u.prefix_mode {
        PrefixMode::Shared => None,
        PrefixMode::Separate => Some(own_prefix),
        PrefixMode::Custom => {
            let p = u.prefix_path.as_deref().map(str::trim).unwrap_or_default();
            if !Path::new(p).is_absolute() {
                return Err(AppError::msg("A custom Wine prefix needs an absolute folder path"));
            }
            Some(p.to_owned())
        }
    };
    let proton = match u.proton_path.as_deref().map(str::trim) {
        None => current.proton_path.clone(),
        Some("") => None,
        Some(p) => Some(p.to_owned()),
    };
    let env = match &u.env {
        None => current.env.clone(),
        Some(env) => {
            for k in env.keys() {
                let valid = !k.is_empty()
                    && !k.starts_with(|c: char| c.is_ascii_digit())
                    && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if !valid {
                    return Err(AppError::msg(format!("Not a valid environment variable name: {k}")));
                }
            }
            env.clone()
        }
    };
    let extra_args = u.extra_args.clone().unwrap_or(current.extra_args.clone());
    crate::launch::command::split_args(&extra_args)?;
    crate::launch::command::split_args(&u.launch_args)?;
    conn.execute(
        "UPDATE installs SET name = ?2, exe_path = ?3, working_dir = ?4, launch_args = ?5, runner = ?6,
                prefix_path = ?7, japanese_locale = ?8, platform = ?9, proton_path = ?10, env_json = ?11, extra_args = ?12,
                steam_app_id = ?13
         WHERE id = ?1",
        params![
            id,
            name,
            u.exe_path.trim(),
            u.working_dir.trim(),
            u.launch_args,
            u.runner,
            prefix,
            u.japanese_locale,
            platform,
            proton,
            serde_json::to_string(&env)?,
            extra_args.trim(),
            steam_app,
        ],
    )?;
    touch_game(conn, current.game_id)
}

/// Hides the install but keeps its sessions, so its playtime still counts.
pub fn archive(conn: &Connection, id: i64) -> AppResult<()> {
    let game_id = get(conn, id)?.game_id;
    conn.execute("UPDATE installs SET archived = 1 WHERE id = ?1", [id])?;
    conn.execute(
        "UPDATE games SET default_install_id = CASE WHEN default_install_id = ?2 THEN NULL ELSE default_install_id END,
                          last_install_id    = CASE WHEN last_install_id    = ?2 THEN NULL ELSE last_install_id END
         WHERE id = ?1",
        params![game_id, id],
    )?;
    touch_game(conn, game_id)
}

fn check_active_install_of(conn: &Connection, game_id: i64, install_id: i64) -> AppResult<()> {
    let i = get(conn, install_id)?;
    if i.game_id != game_id || i.archived {
        return Err(AppError::msg("That install doesn't belong to this game"));
    }
    Ok(())
}

pub fn set_default(conn: &Connection, game_id: i64, install_id: Option<i64>) -> AppResult<()> {
    if let Some(i) = install_id {
        check_active_install_of(conn, game_id, i)?;
    }
    conn.execute("UPDATE games SET default_install_id = ?2 WHERE id = ?1", params![game_id, install_id])?;
    Ok(())
}

/// Remembers the install picked in the Launching selector.
pub fn record_pick(conn: &Connection, game_id: i64, install_id: i64) -> AppResult<()> {
    check_active_install_of(conn, game_id, install_id)?;
    conn.execute("UPDATE games SET last_install_id = ?2 WHERE id = ?1", params![game_id, install_id])?;
    Ok(())
}

pub fn exe_paths(conn: &Connection) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare("SELECT exe_path FROM installs WHERE archived = 0")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

// ── Moving a library to another computer (Phase 6) ───────────────────────────

/// A folder rule for "Fix install paths": paths under `from` move under `to`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RemapRule {
    pub from: String,
    pub to: String,
}

/// One active install whose launcher isn't found, and where the rules would put it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RemapRow {
    pub install_id: i64,
    pub game_id: i64,
    pub game_title: String,
    pub name: String,
    pub exe_path: String,
    /// Where the rules put it (None: no rule matches).
    pub new_exe_path: Option<String>,
    /// The launcher exists at `new_exe_path`; only these are changed by Apply.
    pub found: bool,
}

/// `/mnt/games/` and `D:\Games` alike: forward slashes, no trailing slash.
fn norm(p: &str) -> String {
    let s = p.trim().replace('\\', "/");
    let t = s.trim_end_matches('/');
    if t.is_empty() && s.starts_with('/') { "/".into() } else { t.to_owned() }
}

/// A Windows path (`C:\…`, `C:/…` or `\\server\…`) compares without case.
fn looks_windows(p: &str) -> bool {
    let b = p.as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':') || p.starts_with("\\\\") || p.starts_with("//")
}

/// `path` moved by the first matching rule, with `sep` between the parts below the
/// rule's folder. None when no rule matches.
pub fn remap_path(path: &str, rules: &[RemapRule], sep: char) -> Option<String> {
    let p = norm(path);
    rules.iter().find_map(|r| {
        let from = norm(&r.from);
        if from.is_empty() || r.to.trim().is_empty() {
            return None;
        }
        let same = |a: &str, b: &str| if looks_windows(&from) { a.eq_ignore_ascii_case(b) } else { a == b };
        let prefix = if from == "/" { from.clone() } else { format!("{from}/") };
        let rest = if same(&p, &from) {
            ""
        } else if p.get(..prefix.len()).is_some_and(|head| same(head, &prefix)) {
            &p[prefix.len()..]
        } else {
            return None;
        };
        let to = r.to.trim().trim_end_matches(['/', '\\']);
        let mut out = to.to_owned();
        for part in rest.split('/').filter(|s| !s.is_empty()) {
            out.push(sep);
            out.push_str(part);
        }
        Some(out)
    })
}

/// Active installs whose launcher doesn't exist on this computer.
pub fn missing(conn: &Connection) -> AppResult<Vec<RemapRow>> {
    let mut stmt = conn.prepare(
        "SELECT i.id, i.game_id, g.title, i.name, i.exe_path FROM installs i JOIN games g ON g.id = i.game_id
         WHERE i.archived = 0 AND i.steam_app_id IS NULL ORDER BY g.title COLLATE NOCASE, i.id",
    )?;
    let rows: Vec<RemapRow> = stmt
        .query_map([], |r| {
            Ok(RemapRow {
                install_id: r.get(0)?,
                game_id: r.get(1)?,
                game_title: r.get(2)?,
                name: r.get(3)?,
                exe_path: r.get(4)?,
                new_exe_path: None,
                found: false,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows.into_iter().filter(|r| !Path::new(&r.exe_path).is_file()).collect())
}

/// What "Fix install paths" would do with these rules: every missing install, with its new
/// path and whether the launcher is there.
pub fn remap_preview(conn: &Connection, rules: &[RemapRule]) -> AppResult<Vec<RemapRow>> {
    let sep = std::path::MAIN_SEPARATOR;
    Ok(missing(conn)?
        .into_iter()
        .map(|mut r| {
            r.new_exe_path = remap_path(&r.exe_path, rules, sep);
            r.found = r.new_exe_path.as_deref().is_some_and(|p| Path::new(p).is_file());
            r
        })
        .collect())
}

/// Moves every missing install whose launcher the rules find; the working folder moves by the
/// same rules (or is cleared, so it defaults to the launcher's folder). Returns how many moved.
pub fn remap_apply(conn: &Connection, rules: &[RemapRule]) -> AppResult<usize> {
    let sep = std::path::MAIN_SEPARATOR;
    let mut moved = 0;
    for r in remap_preview(conn, rules)?.into_iter().filter(|r| r.found) {
        let Some(exe) = r.new_exe_path else { continue };
        let old_dir: String = conn.query_row("SELECT working_dir FROM installs WHERE id = ?1", [r.install_id], |x| x.get(0))?;
        let dir = remap_path(&old_dir, rules, sep).filter(|d| Path::new(d).is_dir()).unwrap_or_default();
        conn.execute("UPDATE installs SET exe_path = ?2, working_dir = ?3 WHERE id = ?1", params![r.install_id, exe, dir])?;
        touch_game(conn, r.game_id)?;
        moved += 1;
    }
    Ok(moved)
}

fn touch_game(conn: &Connection, game_id: i64) -> AppResult<()> {
    conn.execute("UPDATE games SET local_modified_at = ?2 WHERE id = ?1", params![game_id, now()])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{games, Db};

    fn info(id: i64, archived: bool) -> InstallInfo {
        InstallInfo {
            id,
            game_id: 1,
            name: String::new(),
            release_id: None,
            exe_path: String::new(),
            working_dir: String::new(),
            launch_args: String::new(),
            runner: "native".into(),
            prefix_path: None,
            proton_path: None,
            japanese_locale: false,
            env: BTreeMap::new(),
            extra_args: String::new(),
            archived,
            date_added: String::new(),
            platform: "lin".into(),
            steam_app_id: None,
            exe_missing: false,
            playtime_s: 0,
            last_played: None,
            play_count: 0,
            release: None,
            patches: vec![],
        }
    }

    fn rules(pairs: &[(&str, &str)]) -> Vec<RemapRule> {
        pairs.iter().map(|(f, t)| RemapRule { from: (*f).into(), to: (*t).into() }).collect()
    }

    #[test]
    fn remap_moves_paths_under_a_folder() {
        let r = rules(&[("/mnt/games/", r"D:\Games"), ("/home/u/VN", r"E:\VN\")]);
        assert_eq!(remap_path("/mnt/games/Kite Story/Game.exe", &r, '\\').as_deref(), Some(r"D:\Games\Kite Story\Game.exe"));
        assert_eq!(remap_path("/home/u/VN/a/b.exe", &r, '\\').as_deref(), Some(r"E:\VN\a\b.exe"), "trailing separators don't double");
        assert_eq!(remap_path("/mnt/games", &r, '\\').as_deref(), Some(r"D:\Games"), "the folder itself");
        assert_eq!(remap_path("/mnt/gamesX/a.exe", &r, '\\'), None, "only whole folder names match");
        assert_eq!(remap_path("/MNT/games/a.exe", &r, '\\'), None, "Linux paths keep their case");
        assert_eq!(remap_path("/opt/x.exe", &r, '\\'), None);
        // The first matching rule wins; Windows paths match without case; any direction works.
        let w = rules(&[(r"c:\games", "/mnt/games"), ("/", r"Z:\")]);
        assert_eq!(remap_path(r"C:\Games\A\a.exe", &w, '/').as_deref(), Some("/mnt/games/A/a.exe"));
        assert_eq!(remap_path("/srv/a.exe", &w, '\\').as_deref(), Some(r"Z:\srv\a.exe"), "a root rule");
        assert_eq!(remap_path("/srv/a.exe", &rules(&[("", r"D:\"), ("/srv", "")]), '\\'), None, "empty rules are ignored");
    }

    #[test]
    fn fix_install_paths_previews_then_moves_only_found_launchers() {
        let tmp = tempfile::tempdir().unwrap();
        let new_root = tmp.path().join("Games");
        std::fs::create_dir_all(new_root.join("Kite Story")).unwrap();
        std::fs::write(new_root.join("Kite Story").join("Game.exe"), "MZ").unwrap();
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = games::create(c, "Kite Story", None)?;
            let found = add(c, g, &NewInstall { exe_path: "/mnt/games/Kite Story/Game.exe".into(), name: None })?;
            let gone = add(c, g, &NewInstall { exe_path: "/mnt/games/Gone/Game.exe".into(), name: None })?;
            let other = add(c, g, &NewInstall { exe_path: "/elsewhere/x.exe".into(), name: None })?;
            assert!(get(c, found)?.exe_missing);
            let r = rules(&[("/mnt/games", &new_root.to_string_lossy())]);
            let preview = remap_preview(c, &r)?;
            assert_eq!(preview.len(), 3, "every missing install is listed");
            let row = |id: i64| preview.iter().find(|p| p.install_id == id).unwrap().clone();
            assert!(row(found).found && row(found).new_exe_path.unwrap().ends_with("Game.exe"));
            assert!(!row(gone).found && row(gone).new_exe_path.is_some(), "mapped, but not there");
            assert_eq!(row(other).new_exe_path, None);

            assert_eq!(remap_apply(c, &r)?, 1);
            let moved = get(c, found)?;
            assert_eq!(Path::new(&moved.exe_path), new_root.join("Kite Story").join("Game.exe"));
            assert_eq!(Path::new(&moved.working_dir), new_root.join("Kite Story"), "working folder moved too");
            assert!(!moved.exe_missing);
            assert_eq!(get(c, gone)?.exe_path, "/mnt/games/Gone/Game.exe", "not found: unchanged, still Missing");
            assert_eq!(missing(c)?.len(), 2);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn initial_selection_order() {
        let list = [info(1, false), info(2, false), info(3, true)];
        assert_eq!(select_initial(Some(2), Some(1), &list), Some(2), "default wins over last picked");
        assert_eq!(select_initial(None, Some(2), &list), Some(2), "then last picked");
        assert_eq!(select_initial(None, None, &list), Some(1), "then first active");
        assert_eq!(select_initial(Some(3), Some(3), &list), Some(1), "archived installs are skipped");
        assert_eq!(select_initial(None, None, &[info(9, true)]), None);
    }

    #[test]
    fn names_are_deduplicated() {
        assert_eq!(unique_name(&[], "Game"), "Game");
        assert_eq!(unique_name(&["Game"], "Game"), "Game (2)");
        assert_eq!(unique_name(&["game", "Game (2)"], "Game"), "Game (3)");
        assert_eq!(default_name(Path::new("/vn/Hoshimi Bay/launcher.exe")), "Hoshimi Bay");
    }

    #[test]
    fn add_dedups_within_game_and_archive_clears_pointers() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = games::create(c, "G", None)?;
            let a = add(c, g, &NewInstall { exe_path: "/x/Game/a.exe".into(), name: None })?;
            let b = add(c, g, &NewInstall { exe_path: "/y/Game/a.exe".into(), name: None })?;
            assert_eq!(get(c, a)?.name, "Game");
            assert_eq!(get(c, b)?.name, "Game (2)");
            assert_eq!(get(c, a)?.working_dir, "/x/Game");

            set_default(c, g, Some(b))?;
            record_pick(c, g, a)?;
            archive(c, b)?;
            let d = games::detail(c, g)?;
            assert_eq!(d.default_install_id, None);
            assert_eq!(d.selected_install_id, Some(a));
            assert!(set_default(c, g, Some(b)).is_err(), "archived install can't be default");
            // A freed-up name can be reused.
            let c3 = add(c, g, &NewInstall { exe_path: "/z/Game/a.exe".into(), name: None })?;
            assert_eq!(get(c, c3)?.name, "Game (2)");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn platform_is_detected_and_editable() {
        let d = tempfile::tempdir().unwrap();
        let w = |n: &str, b: &[u8]| {
            let p = d.path().join(n);
            std::fs::write(&p, b).unwrap();
            p
        };
        assert_eq!(detect_platform(Path::new("/g/Game.EXE")), "win");
        assert_eq!(detect_platform(Path::new("/g/Kite Story.sh")), "lin");
        assert_eq!(detect_platform(&w("game", b"\x7fELF\x02")), "lin");
        assert_eq!(detect_platform(&w("launcher", b"#!/bin/sh\n")), "lin");
        assert_eq!(detect_platform(&w("weird", b"MZ\x90\x00")), "win");
        assert_eq!(detect_platform(&w("data", b"hello")), "oth");

        let db = Db::open_in_memory();
        db.with(|c| {
            let g = games::create(c, "G", None)?;
            let i = add(c, g, &NewInstall { exe_path: "/x/G/g.exe".into(), name: None })?;
            assert_eq!(get(c, i)?.platform, "win");
            let mut u = InstallUpdate {
                name: "G".into(),
                exe_path: "/x/G/g.exe".into(),
                working_dir: "/x/G".into(),
                launch_args: String::new(),
                runner: "native".into(),
                prefix_mode: PrefixMode::Shared,
                japanese_locale: false,
                platform: Some("mac".into()),
                prefix_path: None,
                proton_path: None,
                env: None,
                extra_args: None,
                steam_app: None,
            };
            update(c, i, &u, Path::new("/p"))?;
            assert_eq!(get(c, i)?.platform, "mac", "user choice wins");
            u.platform = None;
            update(c, i, &u, Path::new("/p"))?;
            assert_eq!(get(c, i)?.platform, "mac", "kept when the exe is unchanged");
            u.exe_path = "/x/G/run.sh".into();
            update(c, i, &u, Path::new("/p"))?;
            assert_eq!(get(c, i)?.platform, "lin", "re-detected for a new exe");
            u.platform = Some("ps4".into());
            assert!(update(c, i, &u, Path::new("/p")).is_err());
            Ok(())
        })
        .unwrap();
    }

    // Wine prefixes are Linux-only (custom prefixes must be absolute Unix paths here).
    #[cfg(unix)]
    #[test]
    fn separate_prefix_gets_stable_path() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = games::create(c, "G", None)?;
            let i = add(c, g, &NewInstall { exe_path: "/x/G/g.exe".into(), name: None })?;
            let mut u = InstallUpdate {
                name: "G".into(),
                exe_path: "/x/G/g.exe".into(),
                working_dir: "/x/G".into(),
                launch_args: String::new(),
                runner: "wine".into(),
                prefix_mode: PrefixMode::Separate,
                japanese_locale: true,
                platform: None,
                prefix_path: None,
                proton_path: None,
                env: None,
                extra_args: None,
                steam_app: None,
            };
            update(c, i, &u, Path::new("/data/prefixes"))?;
            let got = get(c, i)?;
            let want = Path::new("/data/prefixes").join(format!("install-{i}"));
            assert_eq!(got.prefix_path.as_deref(), Some(want.to_string_lossy().as_ref()));
            assert!(got.japanese_locale);
            u.prefix_mode = PrefixMode::Shared;
            update(c, i, &u, Path::new("/data/prefixes"))?;
            assert_eq!(get(c, i)?.prefix_path, None);
            // Custom prefix, Proton choice, env and wrapper.
            u.prefix_mode = PrefixMode::Custom;
            u.prefix_path = Some("relative/dir".into());
            assert!(update(c, i, &u, Path::new("/p")).is_err(), "custom prefix must be absolute");
            u.prefix_path = Some("/games/prefixes/fsn".into());
            u.proton_path = Some("GE-Proton9-20".into());
            u.env = Some(BTreeMap::from([("DXVK_HUD".into(), "fps".into())]));
            u.extra_args = Some("gamemoderun".into());
            update(c, i, &u, Path::new("/p"))?;
            let got = get(c, i)?;
            assert_eq!(got.prefix_path.as_deref(), Some("/games/prefixes/fsn"));
            assert_eq!(got.proton_path.as_deref(), Some("GE-Proton9-20"));
            assert_eq!(got.env.get("DXVK_HUD").map(String::as_str), Some("fps"));
            assert_eq!(got.extra_args, "gamemoderun");
            // None keeps; "" resets Proton to the default.
            u.env = None;
            u.extra_args = None;
            u.proton_path = Some(String::new());
            update(c, i, &u, Path::new("/p"))?;
            let got = get(c, i)?;
            assert_eq!((got.proton_path, got.env.len(), got.extra_args.as_str()), (None, 1, "gamemoderun"));
            u.env = Some(BTreeMap::from([("BAD KEY".into(), "1".into())]));
            assert!(update(c, i, &u, Path::new("/p")).is_err());
            u.env = None;
            u.runner = "dosbox".into();
            assert!(update(c, i, &u, Path::new("/p")).is_err());
            Ok(())
        })
        .unwrap();
    }
    /// 0.5.0: an install that launches through Steam has an app ID instead of an executable.
    #[test]
    fn steam_installs_have_an_app_id_and_are_never_missing() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = games::create(c, "G", None)?;
            let s = add_steam(c, g, 812560, None)?;
            let i = get(c, s)?;
            assert_eq!((i.name.as_str(), i.steam_app_id, i.exe_path.as_str(), i.runner.as_str()), ("Steam", Some(812560), "", "native"));
            assert!(!i.exe_missing, "no executable to miss");
            assert!(missing(c)?.is_empty(), "not offered to Fix install paths");
            let summary = games::list(c, &Default::default())?;
            assert_eq!(summary[0].missing_installs, 0, "no Missing badge in the grid");
            // A second one gets its own name; app ID 0 isn't one.
            assert_eq!(get(c, add_steam(c, g, 427980, Some(" Steam "))?)?.name, "Steam (2)");
            assert!(add_steam(c, g, 0, None).is_err());
            assert!(c.execute("UPDATE installs SET steam_app_id = 0 WHERE id = ?1", [s]).is_err(), "the schema refuses it too");
            // A normal install next to it is still reported.
            add(c, g, &NewInstall { exe_path: "/nowhere/g.exe".into(), name: None })?;
            assert_eq!(missing(c)?.len(), 1);
            assert_eq!(games::list(c, &Default::default())?[0].missing_installs, 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn edit_install_sets_keeps_and_clears_the_steam_app() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = games::create(c, "G", None)?;
            let i = add(c, g, &NewInstall { exe_path: "/x/G/g.exe".into(), name: None })?;
            let mut u = InstallUpdate {
                name: "G".into(),
                exe_path: "/x/G/g.exe".into(),
                working_dir: "/x/G".into(),
                launch_args: String::new(),
                runner: "umu".into(),
                prefix_mode: PrefixMode::Shared,
                japanese_locale: false,
                platform: None,
                prefix_path: None,
                proton_path: None,
                env: None,
                extra_args: None,
                steam_app: None,
            };
            update(c, i, &u, Path::new("/p"))?;
            assert_eq!(get(c, i)?.steam_app_id, None, "None keeps it (not a Steam install)");
            // A store link, as VNDB gives it.
            u.steam_app = Some("https://store.steampowered.com/app/812560/".into());
            update(c, i, &u, Path::new("/p"))?;
            let got = get(c, i)?;
            assert_eq!((got.steam_app_id, got.runner.as_str(), got.exe_path.as_str()), (Some(812560), "umu", "/x/G/g.exe"), "the rest is kept");
            assert!(!got.exe_missing);
            u.steam_app = None;
            update(c, i, &u, Path::new("/p"))?;
            assert_eq!(get(c, i)?.steam_app_id, Some(812560), "None keeps it");
            // A Steam install doesn't need an executable; a normal one does.
            u.exe_path = String::new();
            update(c, i, &u, Path::new("/p"))?;
            u.steam_app = Some("not an id".into());
            assert!(update(c, i, &u, Path::new("/p")).unwrap_err().to_string().contains("Steam app ID"));
            u.steam_app = Some(String::new());
            assert!(update(c, i, &u, Path::new("/p")).unwrap_err().to_string().contains("executable"), "cleared: it needs one again");
            u.exe_path = "/x/G/g.exe".into();
            update(c, i, &u, Path::new("/p"))?;
            let back = get(c, i)?;
            assert_eq!(back.steam_app_id, None);
            assert!(back.exe_missing, "a normal install again: its launcher is checked");
            Ok(())
        })
        .unwrap();
    }
}
