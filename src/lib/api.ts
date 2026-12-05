// Typed wrappers around the Tauri commands in src-tauri/src/commands.rs.
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { SeedGame } from "./mock";
import type {
  AppInfo,
  PendingChange,
  FriendFetch,
  FriendInfo,
  NewRoute,
  RecentGame,
  Route,
  RouteSuggestion,
  SessionInfo,
  SessionInput,
  TrayStatus,
  OutboxItem,
  PlannedWrite,
  WritePlan,
  WriteChange,
  WriteResult,
  BlacklistInfo,
  StatsData,
  ImportDecisions,
  ImportPreview,
  ImportSummary,
  ListFields,
  VndbAccount,
  AddVnsResult,
  BackupInfo,
  DepCheck,
  ProtonOption,
  CharacterInfo,
  GameDetail,
  GameSummary,
  GameUpdate,
  InstallUpdate,
  LibraryTag,
  ListQuery,
  Ownership,
  ReleasesData,
  RunningInfo,
  ScanCandidate,
  ScanImport,
  SearchHit,
  LibraryImportSource,
  LibraryImportSummary,
  BackupImport,
  RemapRule,
  RemapRow,
} from "./types";
import { appPlatform } from "./stores/platform.svelte";

export const api = {
  listGames: (query: ListQuery) => invoke<GameSummary[]>("list_games", { query }),
  listLabels: () => invoke<string[]>("list_labels"),
  listTags: (maxSpoiler: number, includeSexual: boolean, hideBlacklisted: boolean) =>
    invoke<LibraryTag[]>("list_tags", { maxSpoiler, includeSexual, hideBlacklisted }),
  blacklistInfo: () => invoke<BlacklistInfo>("blacklist_info"),
  getGame: (id: number) => invoke<GameDetail>("get_game", { id }),
  addGameFromExe: (exePath: string) => invoke<number>("add_game_from_exe", { exePath }),
  updateGame: (id: number, update: GameUpdate) => invoke<void>("update_game", { id, update }),
  deleteGame: (id: number) => invoke<void>("delete_game", { id }),
  setGameLabels: (id: number, labels: string[]) => invoke<void>("set_game_labels", { id, labels }),

  addInstall: (gameId: number, exePath: string, name?: string) =>
    invoke<number>("add_install", { gameId, install: { exePath, name: name ?? null } }),
  updateInstall: (id: number, update: InstallUpdate) => invoke<void>("update_install", { id, update }),
  archiveInstall: (id: number) => invoke<void>("archive_install", { id }),
  setDefaultInstall: (gameId: number, installId: number | null) =>
    invoke<void>("set_default_install", { gameId, installId }),
  pickInstall: (gameId: number, installId: number) => invoke<void>("pick_install", { gameId, installId }),

  scanFolder: (path: string) => invoke<ScanCandidate[]>("scan_folder", { path }),
  importScan: (items: ScanImport[]) => invoke<number>("import_scan", { items }),

  getSettings: () => invoke<Record<string, string>>("get_settings"),
  setSetting: (key: string, value: string) => invoke<void>("set_setting", { key, value }),
  appInfo: () => invoke<AppInfo>("app_info"),
  // 0.3.0: window and tray
  toggleFullscreen: () => invoke<boolean>("toggle_fullscreen"),
  trayStatus: () => invoke<TrayStatus>("tray_status"),
  trayApply: () => invoke<TrayStatus>("tray_apply"),

  listBackups: () => invoke<BackupInfo[]>("list_backups"),
  backupNow: () => invoke<string>("backup_now"),
  restoreBackup: (fileName: string) => invoke<void>("restore_backup", { fileName }),
  deleteBackup: (fileName: string) => invoke<void>("delete_backup", { fileName }),
  // Importing a library from another data folder (first start of a release build)
  importOffer: () => invoke<LibraryImportSource | null>("import_offer"),
  importInspect: (path: string) => invoke<LibraryImportSource>("import_inspect", { path }),
  importLibrary: (path: string, prefixes: boolean) => invoke<LibraryImportSummary>("import_library", { path, prefixes }),
  importDismiss: () => invoke<void>("import_dismiss"),
  // Moving a library between computers (Phase 6)
  importBackupFile: (path: string) => invoke<BackupImport>("import_backup_file", { path }),
  installsMissing: () => invoke<RemapRow[]>("installs_missing"),
  installsRemapPreview: (rules: RemapRule[]) => invoke<RemapRow[]>("installs_remap_preview", { rules }),
  installsRemapApply: (rules: RemapRule[]) => invoke<number>("installs_remap_apply", { rules }),

  // Phase 7: route checklists (every change returns the game's routes in order) and Continue playing
  listRoutes: (gameId: number) => invoke<Route[]>("list_routes", { gameId }),
  addRoutes: (gameId: number, routes: NewRoute[]) => invoke<Route[]>("add_routes", { gameId, routes }),
  renameRoute: (id: number, name: string) => invoke<Route[]>("rename_route", { id, name }),
  setRouteDone: (id: number, done: boolean) => invoke<Route[]>("set_route_done", { id, done }),
  reorderRoutes: (gameId: number, ids: number[]) => invoke<Route[]>("reorder_routes", { gameId, ids }),
  deleteRoute: (id: number) => invoke<Route[]>("delete_route", { id }),
  // 0.3.0: sessions (every change returns the game's sessions, newest first)
  listSessions: (gameId: number) => invoke<SessionInfo[]>("list_sessions", { gameId }),
  addManualSession: (gameId: number, session: SessionInput) => invoke<SessionInfo[]>("add_manual_session", { gameId, session }),
  updateSession: (id: number, session: SessionInput) => invoke<SessionInfo[]>("update_session", { id, session }),
  deleteSession: (id: number) => invoke<SessionInfo[]>("delete_session", { id }),
  routeSuggestions: (gameId: number, maxSpoiler: number) => invoke<RouteSuggestion[]>("route_suggestions", { gameId, maxSpoiler }),
  continuePlaying: (limit: number, hideBlacklisted: boolean) => invoke<RecentGame[]>("continue_playing", { limit, hideBlacklisted }),

  statsData: () => invoke<StatsData>("stats_data"),
  // Phase 9: friends (their public VNDB lists, read without a token; nothing is written)
  friendsList: () => invoke<FriendInfo[]>("friends_list"),
  friendAdd: (input: string) => invoke<FriendFetch>("friend_add", { input }),
  friendRefresh: (id: number) => invoke<FriendFetch>("friend_refresh", { id }),
  friendRemove: (id: number) => invoke<void>("friend_remove", { id }),
  friendStatsData: (id: number) => invoke<StatsData>("friend_stats_data", { id }),
  devSeed: (games: SeedGame[]) => invoke<number>("dev_seed", { games }),
  devDemoCount: (games: SeedGame[]) => invoke<number>("dev_demo_count", { games }),
  devRemoveDemo: (games: SeedGame[]) => invoke<number>("dev_remove_demo", { games }),

  // Launching (Phase 4)
  launchInstall: (installId: number) => invoke<RunningInfo>("launch_install", { installId }),
  /** Asks the game to close; `force` ends it at once ("Force close"). */
  stopSession: (sessionId: number, force = false) => invoke<void>("stop_session", { sessionId, force }),
  runningSessions: () => invoke<RunningInfo[]>("running_sessions"),
  // Phase 5: Wine/Proton
  compatStatus: () => invoke<DepCheck[]>("compat_status"),
  listProtons: () => invoke<ProtonOption[]>("list_protons"),
  prefixDir: (installId: number) => invoke<string>("prefix_dir", { installId }),
  runPrefixTool: (installId: number, tool: "winecfg" | "winetricks") => invoke<void>("run_prefix_tool", { installId, tool }),

  // VNDB (read-only: nothing here writes to VNDB)
  vndbSearch: (query: string) => invoke<SearchHit[]>("vndb_search", { query }),
  vndbMatch: (gameId: number, hit: Pick<SearchHit, "id" | "title" | "alttitle">) =>
    invoke<void>("vndb_match", { gameId, vnId: hit.id, title: hit.title, alttitle: hit.alttitle }),
  /** Adds VNs as "Not installed" games and fetches their data in the background. */
  vndbAdd: (vns: { id: string; title?: string | null; alttitle?: string | null }[], labels: string[]) =>
    invoke<AddVnsResult>("vndb_add", { vns, labels }),
  setGameListFields: (id: number, fields: ListFields) => invoke<void>("set_game_list_fields", { id, fields }),
  // 3b: account (the token goes straight to the system keyring; it's never returned)
  vndbAccount: () => invoke<VndbAccount>("vndb_account"),
  vndbConnect: (token: string) => invoke<VndbAccount>("vndb_connect", { token }),
  vndbDisconnect: () => invoke<VndbAccount>("vndb_disconnect"),
  vndbImportPreview: () => invoke<ImportPreview>("vndb_import_preview"),
  vndbImportApply: (decisions: ImportDecisions) => invoke<ImportSummary>("vndb_import_apply", { decisions }),
  // 3c: write-back. Plan (nothing sent) → confirm in the app → send by one-time IDs.
  vndbWritePlan: (changes: WriteChange[]) => invoke<WritePlan>("vndb_write_plan", { changes }),
  vndbPendingChanges: () => invoke<PendingChange[]>("vndb_pending_changes"),
  vndbWriteSend: (ids: string[]) => invoke<WriteResult[]>("vndb_write_send", { ids }),
  vndbWriteCancel: (ids: string[]) => invoke<void>("vndb_write_cancel", { ids }),
  vndbOutbox: () => invoke<OutboxItem[]>("vndb_outbox"),
  vndbOutboxRetry: (id: number) => invoke<PlannedWrite>("vndb_outbox_retry", { id }),
  vndbOutboxDiscard: (id: number) => invoke<void>("vndb_outbox_discard", { id }),
  vndbUnmatch: (gameId: number) => invoke<void>("vndb_unmatch", { gameId }),
  /** Starts a background refresh; progress arrives as `vndb-progress` events. Returns the VN count. */
  vndbRefresh: (gameIds: number[] | null) => invoke<number>("vndb_refresh", { gameIds }),
  vndbCancel: () => invoke<void>("vndb_cancel"),
  vndbJobRunning: () => invoke<boolean>("vndb_job_running"),
  /** Re-downloads missing or failed images in the background. */
  vndbRetryImages: () => invoke<void>("vndb_retry_images"),

  getReleases: (gameId: number) => invoke<ReleasesData>("get_releases", { gameId }),
  getCharacters: (gameId: number) => invoke<CharacterInfo[]>("get_characters", { gameId }),
  setOwnership: (releaseId: string, ownership: Ownership) => invoke<void>("set_ownership", { releaseId, ownership }),
  addReleaseInstall: (gameId: number, releaseId: string, exePath: string) =>
    invoke<number>("add_release_install", { gameId, releaseId, exePath }),
  linkInstall: (installId: number, releaseId: string | null) => invoke<void>("link_install", { installId, releaseId }),
  setPatchApplied: (gameId: number, releaseId: string, installIds: number[]) =>
    invoke<void>("set_patch_applied", { gameId, releaseId, installIds }),
};

/** Native file picker for a game executable. Returns null if cancelled. */
export async function pickExecutable(): Promise<string | null> {
  const res = await open({
    multiple: false,
    directory: false,
    title: "Choose the game's executable",
    filters: [
      {
        name: "Executables",
        // Windows runs Windows programs only (natively); shortcuts work too.
        extensions: appPlatform.os === "windows" ? ["exe", "bat", "lnk"] : ["exe", "bat", "sh", "x86_64", "AppImage"],
      },
      { name: "All files", extensions: ["*"] },
    ],
  });
  return typeof res === "string" ? res : null;
}

/** File picker for a Choumai backup (`.sqlite`), e.g. one copied over from another computer. */
export async function pickBackupFile(): Promise<string | null> {
  const res = await open({
    multiple: false,
    directory: false,
    title: "Choose a Choumai backup file",
    filters: [
      { name: "Choumai backups", extensions: ["sqlite"] },
      { name: "All files", extensions: ["*"] },
    ],
  });
  return typeof res === "string" ? res : null;
}

/** File picker for Locale Emulator's LEProc.exe (Windows). */
export async function pickLocaleEmulator(): Promise<string | null> {
  const res = await open({
    multiple: false,
    directory: false,
    title: "Choose Locale Emulator's LEProc.exe",
    filters: [{ name: "LEProc.exe", extensions: ["exe"] }],
  });
  return typeof res === "string" ? res : null;
}

export async function pickFolder(title: string): Promise<string | null> {
  const res = await open({ multiple: false, directory: true, title });
  return typeof res === "string" ? res : null;
}

/** Turns a rejected invoke() into a readable message. */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}
