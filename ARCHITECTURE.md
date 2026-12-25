# Architecture

Choumai is a [Tauri 2](https://tauri.app) app: a Rust backend (database, VNDB client, launching and tracking) and a Svelte 5 + TypeScript frontend (a plain Vite SPA, no SvelteKit). The frontend talks to the backend only through Tauri commands (`src/lib/api.ts` ↔ `src-tauri/src/commands.rs`, `vndb_commands.rs`).

## Stack

| Area | Choice |
|---|---|
| Frontend | Svelte 5 + TypeScript + Vite |
| Backend | Tauri 2, Rust, tokio. The `tauri` crate and `@tauri-apps/api`/`cli` stay on the same minor version. |
| Database | SQLite via `rusqlite` (bundled) + `rusqlite_migration`; one `Mutex<Connection>` in Tauri state, WAL mode |
| HTTP | `reqwest` with rustls |
| Secrets | `keyring` v3: Secret Service (KWallet/GNOME Keyring) |
| Images | `<data>/images/<kind>/<id>.<ext>`, served through Tauri's asset protocol |
| Process tracking | An env marker plus a `/proc` scan, and a per-launch session host that is the child subreaper |

## Source layout

```
src/
  lib/            api.ts (commands), types.ts, stores/, and pure, tested logic:
                  stats.ts (My Stats), compare.ts (Friends), releases.ts, routes.ts, blur.ts,
                  vndbid.ts, confirm.ts, chartColors.ts, sessionForm.ts
  components/     the UI (library grid/list, detail modal and its tabs, settings, stats, friends,
                  dialogs, charts/)
  dev/            the browser mock backend (`?mock`) and the modal layout check
src-tauri/src/
  lib.rs          app setup and command registration, window events
  window.rs       window size/position between launches, Start maximized, F11
  tray.rs         the optional system tray (Open, Continue playing, Quit; close to tray)
  paths.rs        where data lives
  commands.rs     library, installs, settings, backups, import
  vndb_commands.rs VNDB account, sync, refresh jobs, friends
  secrets.rs      the VNDB token (keyring only)
  import.rs       importing a library from another Choumai data folder
  db/             schema migrations (sql/), games, installs, sessions, labels, ownership, routes,
                  friends, settings, stats, backups, the VNDB cache
  vndb/           API client (rate limiting, retries, pagination), filters, BBCode → HTML, fetch,
                  images, list sync (import), write-back, friends
  launch/         command building, runners (Wine/umu), desktop environment, session host,
                  process tracker, dependency checks and prefix tools
  steam.rs        Steam app IDs, Steam's library files, matching apps to releases
scripts/          dev server wrapper, tauri wrapper (dev log), release build, public export,
                  check:grid (WebKitGTK layout check)
```

## Data

App data (database, images, backups, Wine prefixes, logs) is in:

1. `$VNL_DATA_DIR` if set,
2. `./dev-data/` in debug builds,
3. the per-user app data folder in release builds (`~/.local/share/app.choumai.launcher/` on Linux).

### Database model

A **game** is one VN: one VNDB entry, or a local entry not matched to VNDB. Launch settings belong to **installs**. Play sessions belong to the game and usually to an install.

- `games`: title, VNDB ID (unique, optional), notes, my score (×10 like VNDB), start/finish dates, default and last-used install, sync timestamps.
- `installs`: per game; executable, working dir, arguments, runner (`native|wine|umu`), prefix, Proton version, Japanese locale, environment, wrapper command, platform, linked release. Removing an install archives it, and its playtime still counts.
- `sessions`: per game, with the install it ran (optional); start, heartbeat, end, duration, status (`running|ok|recovered|failed`), log file. Manual sessions (played elsewhere, entered in the Sessions dialog) are marked `manual`, and edited ones carry `edited_at`.
- `labels` + `game_labels`, optionally linked to VNDB labels.
- `release_ownership`: my data about a release (list status, store, URL, DRM, notes). `install_patches`: patch releases applied to an install.
- `routes`: per-game route checklists (local only).
- `friends`, `friend_labels`, `friend_entries`, `friend_releases`: cached public lists of other VNDB users.
- `settings` (key/value; the backend only accepts keys on its allow-list) and `vndb_outbox` (failed write-backs waiting for retry).
- The **VNDB cache** (`vndb_vns`, `vndb_releases`, `vndb_characters`, `vndb_staff`, their link tables, `vndb_images`, search cache) holds query columns plus the raw JSON, and can always be rebuilt.

Playtime, last played and play count are summed over all of a game's installs, including archived ones.

Migrations live in `src-tauri/src/db/sql/`. Before any pending migration the database is backed up (`VACUUM INTO` + integrity check), and a failed backup aborts the migration. There's also a daily backup with retention, manual backups and restore (`db/backup.rs`, `Db::replace_with`).

## VNDB

- **Client** (`vndb/client.rs`): a single request queue behind a token bucket under VNDB's 200 requests / 5 minutes, backoff on 429/5xx, internal pagination, pages of at most 100 results, and only the fields that are needed. Every request sends a `Choumai/<version> (+repository URL)` User-Agent (`net.rs`).
- **Networking** (`net.rs`): DNS answers are interleaved by address family with a short connect timeout. After a connect failure the session prefers IPv4, which covers networks with broken IPv6. Interactive actions run in `client::fail_fast`, where a network error isn't retried.
- **Metadata** (`vndb/fetch.rs`): `/vn`, `/release`, `/character` and `/staff` for each library VN, plus covers, character images and release images (at most 4 downloads at a time). Descriptions are converted from BBCode to safe HTML in Rust.
- **Account** (`secrets.rs`, `vndb/account.rs`): the token lives only in the system keyring (in memory for the session when there's no keyring). It has a redacted `Debug` and isn't serialisable, and error messages never contain it.
- **List import** (`vndb/sync.rs`): reads the user's list, builds a preview grouped into updates, conflicts, match suggestions and new VNs, and applies only what the user accepts. Per-field timestamps decide which side changed.
- **Write-back** (`vndb/writeback.rs`): off by default. Changes are planned into exact requests under one-time IDs, shown to the user, and sent only after confirmation. Failures go to an outbox for retry.
- **Friends** (`vndb/friends.rs`): other users' public lists are read **without a token** and never written to.

## Launching and playtime (Linux)

1. A `running` session row is created with a fresh marker.
2. Choumai starts itself as `choumai --session-host` with the launch spec. The host calls `setsid` (the game survives closing Choumai) and becomes the child subreaper. It starts the game with `VNL_SESSION=<marker>` and its output going to the session log, then reaps every descendant.
3. A tracker scans `/proc` every 2 s. Session members are processes carrying the marker plus everything under the host. Wine infrastructure (`wineserver`, `services.exe`, …) and helpers (editors, browsers, `xdg-open`) don't count. The session ends when the last member was seen. Sessions under 10 s, or with no member ever seen, are `failed` and don't count as playtime.
4. The host also watches the game with the same rules and writes what it saw (first and last sighting, playtime, whether it ended, exit code) to `<data>/sessions/<id>.json` (`launch/host_state.rs`). It never touches the database.
5. Playtime is the sum of the gaps between sightings; a gap over 60 s (a suspended computer, a clock jump) doesn't count.
6. On startup, `running` sessions reattach if their processes are alive. Otherwise they're closed from the host's state file (`ok` at the game's real end), or, without one, at their last heartbeat as `recovered`.
7. Tracking doesn't depend on the window: with the tray enabled, closing the window only hides it, and the tracker thread keeps running. Quitting Choumai leaves games running; they reattach on the next start.

**Steam installs** (`steam.rs`, `launch/steam_watch.rs`): an install with a `steam_app_id` is started with `steam -applaunch <id>`, which also starts Steam if needed. Steam runs the game itself, so there's no session host and no marker of ours.
- The tracker finds the game by `SteamAppId=<id>` in its environment. Steam's wrappers, the runtime container and Proton's own processes carry it too; they're told apart by their command lines (`tracker::is_steam_wrapper`) and names.
- The session shows "Starting…" until the game appears: up to 10 minutes, longer while Steam is seen preparing it.
- `choumai --steam-watch` stands in for the session host as a pure observer: it reads `/proc` and writes the same state file, so sessions stay right while Choumai is closed.
- Stop sends SIGTERM to the game's processes only, never to Steam or the container around the game.
- "Find Steam games…" reads `libraryfolders.vdf` and `appmanifest_*.acf` (never writes to Steam's folders) and matches apps to cached releases by their Steam store links.

**Manual sessions** (Sessions dialog in the launch panel): playtime entered by hand (date, start time, duration, optional install) is stored as an `ok` session marked `manual`, and counts everywhere tracked time does. Sessions can be edited (stamped `edited_at`) or deleted, except while running.

**Runners** (`launch/runners.rs`): `native` (ELF or `#!` scripts), `wine` (`wine <exe>` with `WINEPREFIX`), `umu` (`umu-run` with `WINEPREFIX`, `GAMEID`, `PROTONPATH`). The environment is layered in this order: desktop session, then runner, then Japanese locale, then the install's own variables, then the marker. While Wine/Proton is still preparing a prefix, the session waits, and the session start moves to the game's first appearance.

**Stopping a game** asks it to quit and never forces anything on its own, so a game can answer with its own "Quit?" dialog. After 5 s without the game closing, the UI offers **Force close**. Native Linux games get SIGTERM. Wine/Proton games get Wine's `taskkill` without `/F`, run in the install's prefix and runner (`runners::close_command`; umu with `PROTON_VERB=runinprefix`), which sends WM_CLOSE to the game's windows. SIGTERM would end a Wine process at once.

## Windows (no longer supported)

Choumai is Linux-only; 0.3.1 was the last Windows release. The Windows code was removed in 0.4.0: the Job Object session host and tracker, the Windows launch rules and Locale Emulator support, and the Windows branches of the settings UI. It's still in git at tag `v0.3.1`. The Windows process names in `launch/tracker.rs` stay, because Wine uses them.

What stays is the part that moves a library between computers (`migrate.rs`): importing a backup file, marking installs whose launcher isn't on this computer as Missing, and Settings → Fix install paths.

## Frontend notes

- Every statistic is computed in pure, tested modules (`src/lib/stats.ts`, `compare.ts`) from one backend read, so stats work offline and use local days.
- Charts are small SVG components (`components/charts/`) with a fixed, validated categorical palette, hover tooltips and a screen-reader table.
- Menus and popovers inside the modal are portalled (`src/lib/portal.ts`) so blurred panels can't hide them.
- Confirmations use the in-app `ui.confirm` (`src/lib/confirm.ts`), never the native `confirm()`. In Tauri the native one can return a Promise, which is always truthy.
- The detail modal's right panel has exactly one scroll area; `src/dev/layout-check.ts` asserts nothing overlaps.

## Dev server

- Component CSS is injected from each component's JS in dev (`emitCss` only for builds). Separate style modules depend on an in-memory cache that a fresh server or a compile error can miss, and Vite then reads the raw `.svelte` file as CSS.
- All dependencies are pre-bundled up front (`optimizeDeps.include = APP_DEPS`, checked by a test), so Vite never discovers one mid-session and reloads the page.
- A dev-only plugin sends `Cache-Control: no-store` (WebKitGTK replays cached subresources otherwise) and answers stray style-module requests itself.

## Release builds

`npm run release` builds the RPM and AppImage (Linux only) with `--remap-path-prefix`, so no build-machine path ends up in the binary, and then checks the binary for leftovers. The AppImage is built in an Ubuntu 22.04 Podman container (`scripts/appimage.mjs`) and must not need a glibc newer than 2.35 (`scripts/glibc-check.mjs` reads every bundled ELF file's version requirements). The desktop entry template is `src-tauri/linux/choumai.desktop`. Its `StartupWMClass` matches the Wayland app id (`choumai`), so the task manager shows the right icon.
