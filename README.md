# Choumai

A visual novel library and launcher for Linux and Windows. Choumai keeps track of your VNs and their installs, pulls metadata from [VNDB](https://vndb.org), syncs your VNDB list, launches games natively or through Wine/Proton, and tracks how long you play.

**Status:** 0.2.1 for Linux (built and tested on Fedora KDE Plasma) and 0.2.0 for Windows 11. 0.2.0 is the first Windows release; 0.2.1 fixes the AppImage on older Linux distributions and is Linux-only.

![The Choumai library: a grid of VN covers with filters, search and sort](docs/screenshots/library.png)

## Features

- **Library:** a cover grid or list with search, sort, label/tag filters and an adjustable tile size, a "Continue playing" row, and an optional blur for NSFW covers (by VNDB's image ratings or the game's age rating).
- **VNDB metadata:** match a game by title or VNDB ID, or add VNs straight from VNDB. Description, tags, releases, characters, staff and images are cached locally, so the library works offline.
- **Releases and installs:** one game can have several installs (editions, languages, patches), each linked to a VNDB release. You can track which releases you own, where from, and whether they have DRM.
- **Your VNDB list:** import your score, dates and labels with a preview before anything changes. Writing changes back to VNDB is opt-in, and every write is shown and confirmed first.
- **Launching:** on Linux, native games (including `.sh` launchers), or Windows games through Wine or Proton (via [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher)). Prefix, Proton version, Japanese locale, environment variables and wrapper commands (e.g. `gamemoderun`) can be set per install. On Windows, games run directly, with an optional Japanese locale through [Locale Emulator](https://github.com/xupefei/Locale-Emulator).
- **Playtime tracking:** follows the whole process tree, so launchers that hand off to the real game are counted correctly. Sessions survive closing Choumai, and crashes are recognised. Stop asks the game to quit the normal way, so it can show its own "Quit?" dialog; Force close is there if it doesn't respond.
- **My Stats:** scores, tags, playtime per month, a play calendar, backlog estimate, favourite writers and artists, a year in review, and more.
- **Friends:** compare your list with other VNDB users' public lists: taste match, VNs in common and recommendations.
- **Route checklists** per game.
- **Backups:** the library database is backed up automatically before every update to its format and once a day, with restore from Settings.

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
sudo dnf install ./Choumai-0.2.1-1.x86_64.rpm
```

This adds Choumai to your application menu (under Games).

**AppImage (any distribution):**

```sh
chmod +x Choumai_0.2.1_amd64.AppImage
./Choumai_0.2.1_amd64.AppImage
```

The AppImage needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and later distributions of about that age, current Void Linux and Arch).

Your library is stored in `~/.local/share/app.choumai.launcher/`.

### Windows 11

Download `Choumai_0.2.0_x64-setup.exe` and run it. It installs for your user account only, so it doesn't need administrator rights, and adds Choumai to the Start menu. If Microsoft Edge WebView2 is missing (it comes with Windows 11), the installer downloads it.

- **SmartScreen:** the installer isn't code-signed, so Windows may show "Windows protected your PC". Click **More info**, then **Run anyway**. You can compare the file's SHA-256 with the one listed in the release notes first (`Get-FileHash .\Choumai_0.2.0_x64-setup.exe` in PowerShell).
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
npm run release      # Linux: RPM + AppImage (needs Podman); Windows: setup.exe + MSI
```

## Credits and notes

- **VNDB:** visual novel metadata and images come from [VNDB](https://vndb.org) through its public [API](https://api.vndb.org/kana). Choumai is not affiliated with or endorsed by VNDB. Please respect VNDB's API usage limits; Choumai stays well under them and identifies itself with a `Choumai/<version>` User-Agent. The test fixtures contain the structure of a few VNDB entries, with their descriptive texts replaced by placeholders.
- **Built with AI assistance:** most of the code was written with Anthropic's Claude (Claude Code), with the design, testing on real hardware and review done by the author.
- Choumai's name and logo are its own. It isn't affiliated with any VN publisher or store.

## License

Choumai is free software under the [GNU General Public License v3.0 or later](LICENSE).
