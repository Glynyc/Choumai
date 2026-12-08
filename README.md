# Unfortunately my PC ran into issues, so I'll be retiring this project for the time being. 
Choumai

A visual novel library and launcher for Linux and Windows. Choumai keeps track of your VNs and their installs, pulls metadata from [VNDB](https://vndb.org), syncs your VNDB list, launches games natively or through Wine/Proton, and tracks how long you play.

**Status:** 0.3.1 for Linux and Windows 11. Choumai is developed and tested mainly on Linux (Fedora KDE Plasma); the Windows version gets less testing, so please report anything that doesn't work there.

![The Choumai library: a grid of VN covers with filters, search and sort](docs/screenshots/library.png)

## Features

**Library**
- A cover grid or list with search, sort, an adjustable tile size, and filters for labels, tags (include or exclude), install status and release ownership.
- A "Continue playing" row with your most recently played games and a Resume button.
- Games you don't have installed are marked "Not installed" (and dimmed, if you like); games whose files aren't on this computer are marked "Missing".
- Blacklisted games can be hidden everywhere.
- Add games by picking their executable, by scanning a folder, or straight from VNDB by title, ID or link.

**VNDB**
- Match a game to VNDB by title or ID. Description, tags, releases, characters, staff and images are cached locally, so the library works offline.
- Import your VNDB list (score, start and finish dates, labels, owned releases) with a preview of every change and side-by-side conflicts.
- Writing changes back to VNDB is opt-in, and every write is shown and confirmed first. Failed writes wait in an outbox until you retry them.
- Your API token is kept only in the system keyring.

**Releases and installs**
- Releases grouped by language, with platforms, age ratings, editions and flags (patch, MTL, freeware, censored/uncensored).
- One game can have several installs (editions, languages, patches), each linked to its VNDB release. Track which releases you own, where you got them, and whether they have DRM. Mark patch releases as applied to an install.
- Archiving an install hides it but keeps its playtime.

**Launching**
- Each install has its own launch arguments, environment variables and wrapper command (e.g. `gamemoderun` or `mangohud`), on Linux and Windows.
- Linux: native games (including `.sh` launchers), or Windows games through Wine or Proton (via [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher)). Prefix, Proton version and Japanese locale are set per install, with prefix tools (winecfg, winetricks) and a check for missing dependencies.
- Windows: games run directly, with an optional Japanese locale through [Locale Emulator](https://github.com/xupefei/Locale-Emulator).
- Stop asks the game to quit the normal way, so it can show its own "Quit?" dialog; Force close is there if it doesn't respond.

**Playtime**
- Tracking follows the game's whole process tree, so launchers that hand off to the real game are counted correctly, and helpers such as browsers or text editors aren't.
- Sessions survive closing Choumai and are picked up again on the next start; crashes and failed launches are recognised and don't count.
- Add playtime by hand (another computer, or before you used Choumai), and edit or delete any session. Manual time is marked as such in the stats.

**Spoilers and NSFW**
- Spoiler tags and spoiler characters stay hidden unless you choose a spoiler level, with a per-view reveal.
- Optional blur for NSFW images (by VNDB's image ratings) and for covers of 18+ games, without re-downloading anything.

**Routes**
- A checklist of routes per game, with progress badges in the library. Routes can be suggested from the VN's main characters.

**My Stats and Friends**
- Scores, tags, playtime per month, a play calendar with streaks, backlog estimate, completion, your scores vs VNDB's, favourite writers and artists, a year in review, and more.
- Compare your list with other VNDB users' public lists: their stats, taste match, VNs in common and recommendations. Friends' lists are read without your token and stay on your PC.

**Window and tray**
- Choumai remembers its window size (and position, except on Wayland), can start maximized, and F11 toggles fullscreen.
- An optional system tray icon keeps Choumai running when you close the window, with Open, Continue playing and Quit in its menu. Playtime is still tracked while it's in the tray.

**Your data**
- The library database is backed up automatically before every update to its format and once a day, with restore from Settings.
- Move your library between computers, including from Linux to Windows, with a backup file; Fix install paths moves installs to their new folders.
- Linux packages: an RPM for Fedora and similar, and an AppImage for other distributions.

What's planned next is in the [roadmap](ROADMAP.md).

### Screenshots

<table>
  <tr>
    <td width="33%"><a href="docs/screenshots/detail.png"><img src="docs/screenshots/detail.png" alt="A game's detail view: description, tags, staff, and the launch panel with playtime and runner settings"></a></td>
    <td width="33%"><a href="docs/screenshots/releases.png"><img src="docs/screenshots/releases.png" alt="The Releases tab: releases grouped by language, with platforms, age ratings, ownership and install status"></a></td>
    <td width="33%"><a href="docs/screenshots/stats.png"><img src="docs/screenshots/stats.png" alt="My Stats: library totals, score distribution and playtime per month"></a></td>
  </tr>
  <tr>
    <td align="center">Game details</td>
    <td align="center">Releases and installs</td>
    <td align="center">My Stats</td>
  </tr>
</table>

## Install

Download Choumai from the [Releases](https://github.com/Glynyc/Choumai/releases) page.

### Linux

**RPM (Fedora and similar):**

```sh
sudo dnf install ./Choumai-0.3.1-1.x86_64.rpm
```

This adds Choumai to your application menu (under Games).

**AppImage (any distribution):**

```sh
chmod +x Choumai_0.3.1_amd64.AppImage
./Choumai_0.3.1_amd64.AppImage
```

The AppImage needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and later distributions of about that age, current Void Linux and Arch).

Your library is stored in `~/.local/share/app.choumai.launcher/`.

### Windows 11

Download `Choumai_0.3.1_x64-setup.exe` and run it. It installs for your user account only, so it doesn't need administrator rights, and adds Choumai to the Start menu. If Microsoft Edge WebView2 is missing (it comes with Windows 11), the installer downloads it.

- **SmartScreen:** the installer isn't code-signed, so Windows may show "Windows protected your PC". Click **More info**, then **Run anyway**. You can compare the file's SHA-256 with the one listed in the release notes first (`Get-FileHash .\Choumai_0.3.1_x64-setup.exe` in PowerShell).
- **Japanese locale:** many older or untranslated VNs need a Japanese system locale. Choumai uses [Locale Emulator](https://github.com/xupefei/Locale-Emulator/releases) for this instead of changing your system settings. Unpack it anywhere and pick its `LEProc.exe` in Settings → Compatibility (Choumai also finds it in `Program Files` or next to Choumai). Then turn on "Japanese locale" for an install.
- **Your library** is stored in `%APPDATA%\app.choumai.launcher\`. Your VNDB token goes into the Windows Credential Manager.
- **Coming from Linux:** on Linux, use Settings → Backups → "Back up now" and copy the `.sqlite` file from the `backups` folder. On Windows, choose Settings → Backups → "Import a backup file…". Covers download again, installs that only run on Linux are archived (their playtime is kept), and Settings → Fix install paths moves the remaining installs to their new folders.

Uninstall Choumai from Windows Settings → Apps. Your library in `%APPDATA%` is kept unless you tick "Delete the application data" in the uninstaller.

## Requirements

These are for Linux. On Windows, Choumai needs nothing else (Locale Emulator is optional, see above).

The RPM pulls in its own dependencies (WebKitGTK 4.1, GTK 3). For running Windows games and Japanese VNs you'll also want the following. Fedora package names are shown; Choumai's Settings → Wine / Proton page checks for them and shows the commands for anything missing.

| What | Fedora package | Needed for |
|---|---|---|
| Wine | `wine` | Windows games with the Wine runner |
| umu-launcher | not in Fedora's repos; install the zipapp (see below) | Windows games through Proton (recommended); it downloads GE-Proton on first use |
| winetricks | `winetricks` | optional, installing runtimes into a prefix |
| Japanese locale | `glibc-langpack-ja` | running games with `LANG=ja_JP.UTF-8` (many untranslated or older VNs need it) |
| Japanese fonts | `google-noto-sans-cjk-fonts` (Noto CJK) | Japanese text in games and in Choumai |
| A Secret Service keyring | KWallet (`kf6-kwallet`) or GNOME Keyring | keeping your VNDB API token safe |
| AppIndicator library | `libayatana-appindicator-gtk3` (the RPM recommends it) | the optional system tray icon; on GNOME also the AppIndicator extension |

```sh
sudo dnf install wine winetricks glibc-langpack-ja google-noto-sans-cjk-fonts
```

**umu-launcher** isn't in Fedora's repos. Install the self-contained zipapp from [its releases](https://github.com/Open-Wine-Components/umu-launcher/releases) (replace `1.4.4` with the latest version):

```sh
curl -fLO https://github.com/Open-Wine-Components/umu-launcher/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar
tar xf umu-launcher-1.4.4-zipapp.tar
sudo install -m 755 umu/umu-run /usr/local/bin/umu-run
```

Older 32-bit VNs under Proton may also need the 32-bit graphics drivers:

```sh
sudo dnf install mesa-vulkan-drivers.i686 vulkan-loader.i686 mesa-dri-drivers.i686 mesa-libGL.i686
```

## VNDB account (optional)

Choumai reads VNDB's public data without an account. To import your own list, create an API token on vndb.org (My Profile → Applications) with "Access to my list" and paste it into Settings → VNDB account.

- The token is stored only in your system keyring, never in Choumai's files.
- Nothing is written to your VNDB list unless you turn write-back on, and even then every change is shown and confirmed first.
- Friends' lists are read without your token, so only their public entries are visible. They're kept on your PC only.

## Building from source

See [CONTRIBUTING.md](CONTRIBUTING.md) for the development setup and [ARCHITECTURE.md](ARCHITECTURE.md) for how Choumai is put together. In short:

```sh
npm ci
npm run tauri dev    # development build, data in ./dev-data
npm run release      # Linux: RPM + AppImage (needs Podman); Windows: setup.exe
```

## Credits and notes

- **VNDB:** visual novel metadata and images come from [VNDB](https://vndb.org) through its public [API](https://api.vndb.org/kana). Choumai is not affiliated with or endorsed by VNDB. Please respect VNDB's API usage limits; Choumai stays well under them and identifies itself with a `Choumai/<version>` User-Agent. The test fixtures contain the structure of a few VNDB entries, with their descriptive texts replaced by placeholders.
- **Built with AI assistance:** most of the code was written with Anthropic's Claude (Claude Code), with the design, testing on real hardware and review done by the author.
- Choumai's name and logo are its own. It isn't affiliated with any VN publisher or store.

## License

Choumai is free software under the [GNU General Public License v3.0 or later](LICENSE).
