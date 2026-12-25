# Roadmap

Choumai is an offline-first visual novel library and launcher built around VNDB: your collection lives on your computer and stays in sync with your VNDB list.

This page shows what's planned. These are plans, not promises: there are no dates, and the order can change. Choumai is for Linux only: 0.3.1 was the last Windows release.

## Now: stability (0.5.x)

Before new features, the focus is on making what's there solid.

- No freezes during long actions (VNDB refresh, folder scans, restoring backups)
- Good performance with large libraries (thousands of VNs)
- Testing with more engines and launchers (Ren'Py, KiriKiri, DMM and DLsite launchers, Steam editions)
- Wider Linux testing (Steam Deck, Ubuntu, Debian)
- Stutter when scrolling and hovering covers on some systems, AppImage or not (likely WebKitGTK's GPU rendering with some graphics drivers)

## Next: smaller features

- A getting-started guide when your library is empty
- Editable personal notes for each VN, synced to your VNDB list notes
- Title language setting
- Custom covers
- Choosing where backups are saved

## Later: bigger features

- Save file backups for each VN
- Discord Rich Presence (opt-in, off by default)

## Ideas (maybe)

Not committed, but being considered.

- Quick-launch for text hookers (Textractor, LunaTranslator) alongside a game
- A helper for video codecs in Wine/Proton, for older engines with broken video
- Themes and visual customization
- A "Reduce visual effects" setting (no backdrop blur, fewer animations) for systems where the interface is slow
- Applying patch files you already have
- Finding a Steam game's VNDB entry from its Steam app ID, for games that aren't in the library yet

## Not planned

- **Windows.** Choumai is Linux-only from now on. The 0.3.1 Windows installer stays available, without updates or fixes.
- **VNs that aren't on VNDB.** VNDB is Choumai's source of truth. If a VN is missing, it can be added to VNDB itself.
- **Downloading games, patches or other files.** Choumai manages what you already have.
- **A store or discovery browser.** For finding new VNs, [vndb.org](https://vndb.org) does it best.

## Suggestions

Missing something? Open a feature request on [GitHub Issues](https://github.com/Glynyc/Choumai/issues).
