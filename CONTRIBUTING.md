# Contributing

Thanks for your interest in Choumai! Bug reports, ideas and pull requests are welcome. For anything bigger than a small fix, please open an issue first, so we can agree on the approach.

## Development setup (Fedora)

```sh
# Toolchain and Tauri's build dependencies
sudo dnf install rust cargo nodejs npm \
  webkit2gtk4.1-devel openssl-devel curl wget file libappindicator-gtk3-devel librsvg2-devel libxdo-devel
sudo dnf group install c-development

npm ci
npm run tauri dev
```

## Development setup (Windows 11)

Install Git, Node.js, Rust (the `stable-msvc` toolchain from rustup) and the Visual Studio 2022 Build Tools with the "Desktop development with C++" workload. Then `npm ci` and `npm run tauri dev` as above. The first `npm run tauri build` / `npm run release` downloads NSIS and WiX to `%LOCALAPPDATA%\tauri`.

## Release builds

`npm run release` builds the packages for publishing. On Linux:

- The **RPM** is built on the machine itself (`src-tauri/target/release/bundle/rpm/`).
- The **AppImage** is built in a rootless [Podman](https://podman.io) container running Ubuntu 22.04 (`container/appimage.Containerfile`, `scripts/appimage.mjs`), so it needs only glibc 2.35 instead of the build machine's. The first run builds the image (Rust, Node and Tauri's libraries; a few GB). Its caches live in `.container/` and its output in `src-tauri/target-appimage/release/bundle/appimage/` (both gitignored). Podman: `sudo dnf install podman`.
- The build fails if the binary contains build-machine paths, or if any file in the AppImage needs a glibc newer than 2.35 (checked with `readelf` from binutils).
- `npm run release -- --bundles rpm` builds only the RPM (no container).

## Notes

- Debug builds keep all data in `./dev-data/` (gitignored). Set `VNL_DATA_DIR` to use another folder.
- `npm run tauri dev` also writes its whole output to `dev-data/dev.log` (the previous run is in `dev.prev.log`). Please attach it to bug reports about the dev setup.
- In the dev window, F5 or Ctrl+R reloads the page.

### Working without Tauri

`npm run dev` and `http://localhost:1420/?mock` run the UI in a normal browser against an in-memory mock backend with invented demo data (`src/dev/mock-backend.ts`). Useful parameters:

- `&open=<gameId>&tab=releases|characters|routes` opens a game
- `&stats`, `&friends` (`&compare`), `&settings` open those pages
- `&set=key:value,…` presets settings
- `&layoutcheck` runs the modal layout check
- `&hold=<ms>` delays the load event (for headless screenshots)

## Checks

Run these before sending a pull request:

```sh
npm run check        # svelte-check / TypeScript
npm run test:ui      # frontend logic tests (Node's test runner)
cd src-tauri && cargo clippy --all-targets && cargo test
```

`npm run check:grid` renders the library and the detail modal in WebKitGTK inside a headless, fully isolated `kwin_wayland`, and checks the layout at several window sizes. It needs `kwin_wayland`, `dbus-run-session`, `python3-gobject` and `webkit2gtk4.1`, and never touches your desktop session.

Rust code isn't `cargo fmt`-clean as a whole. Please don't reformat files you aren't changing, and don't run Prettier on `.svelte` files.

## Ground rules

These protect users' data and accounts. Changes that break them won't be merged.

- **The VNDB API token is only ever stored in the system keyring.** Never in the database, config files, logs, `Debug` output or error messages.
- **Nothing is written to VNDB without an explicit confirmation of that exact change by the user.** Write-back stays off by default. Friends' lists are never written to, and they're read without a token.
- **Respect VNDB's limits:** go through the shared client (rate limiting, small pages, only the fields you need).
- **No native `confirm()`:** use `ui.confirm({ … })`. Destructive actions use `danger`.
- **Database changes** go in a new migration in `src-tauri/src/db/sql/` with a test. Never edit an existing migration.
- **New settings keys** must be added to the backend allow-list (`db/settings.rs`); `src/lib/settings.test.ts` checks this.
- **New npm dependencies** imported in `src/` must be added to `APP_DEPS` in `vite.config.ts`; `src/lib/deps.test.ts` checks this.
- **Statistics and comparison logic** stays in the pure, tested modules in `src/lib/`.
- **Don't add real people's data** (VNDB usernames, lists) to tests or fixtures. Use invented data.

## Commits

Small, focused commits with a message saying what changed and why. Please include tests for new logic.

## License

By contributing, you agree that your contributions are licensed under the [GPL-3.0-or-later](LICENSE), like the rest of Choumai.
