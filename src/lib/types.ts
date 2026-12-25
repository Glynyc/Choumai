// Mirrors the Rust types in src-tauri/src/db (serde camelCase).

export type Runner = "native" | "wine" | "umu";
export type PrefixMode = "shared" | "separate" | "custom";
export type SortKey = "name" | "lastPlayed" | "playtime" | "releaseDate";
export type ViewMode = "grid" | "list";
export type InstallStatus = "all" | "installed" | "notInstalled";
/** Platform an install is built for (VNDB codes) */
export type InstallPlatform = "win" | "lin" | "mac" | "oth";
/** Ownership filter value for "no release has a list status" */
export const NOT_ON_LIST = -1;

/** Every game, name-sorted, no filters. */
export const ALL_GAMES: ListQuery = {
  search: "", sort: "name", asc: true, labels: [], installStatus: "all", ownership: [], tagsInclude: [], tagsExclude: [], maxSpoiler: 0,
};

export interface ListQuery {
  search: string;
  sort: SortKey;
  asc: boolean;
  labels: string[];
  installStatus: InstallStatus;
  /** rlist statuses 0–4 or NOT_ON_LIST; a game matches if any release has one. Empty = all */
  ownership: number[];
  tagsInclude: string[];
  tagsExclude: string[];
  /** Tags above this spoiler level don't count */
  maxSpoiler: number;
  /** Only these games (My Stats click-through) */
  gameIds?: number[] | null;
  /** Leave out games with the VNDB Blacklist label */
  hideBlacklisted?: boolean;
}

export interface BlacklistInfo {
  /** The local name of the Blacklist label, if it exists */
  label: string | null;
  count: number;
}

export interface GameSummary {
  /** Age rating (VNDB minage): the owned releases' highest if known, else all releases'. */
  minAge: number | null;
  id: number;
  title: string;
  originalTitle: string | null;
  vndbId: string | null;
  developer: string | null;
  releaseDate: string | null;
  /** VNDB rating, 10–100 */
  rating: number | null;
  labels: string[];
  /** Active (not archived) installs */
  installCount: number;
  /** Seconds, summed over all installs including archived ones */
  playtimeS: number;
  lastPlayed: string | null;
  playCount: number;
  dateAdded: string;
  /** Cached VNDB cover, with NSFW flags */
  cover: ImageRef | null;
  /** Route checklist (Phase 7): ticked off / all */
  routesDone: number;
  routesTotal: number;
  /** Active installs whose launcher isn't found on this computer (Phase 6). Equal to
   * installCount (and > 0): the game can't start, the grid shows "Missing". */
  missingInstalls: number;
}

/** A route to tick off (Phase 7, local only). */
export interface Route {
  id: number;
  gameId: number;
  name: string;
  position: number;
  done: boolean;
  doneAt: string | null;
  /** The VNDB character it was suggested from */
  characterId: string | null;
}

export interface NewRoute {
  name: string;
  characterId?: string | null;
}

/** A main heroine who could be a route. */
export interface RouteSuggestion {
  characterId: string;
  name: string;
  original: string | null;
}

/** "Continue playing": a recently played game and the install Resume launches. */
export interface RecentGame extends GameSummary {
  /** Last-used install if still active, else the selector's default. None: no active installs */
  resumeInstallId: number | null;
  resumeInstallName: string | null;
}

export interface ImageRef {
  id: string;
  url: string;
  /** Downloaded file (served via the asset protocol), if any */
  localPath: string | null;
  /** VNDB averages: 0 safe … 2 explicit / brutal */
  sexual: number;
  violence: number;
  /** Why the last download failed */
  error: string | null;
}

export interface ReleaseBrief {
  id: string;
  title: string;
  /** Main language first */
  languages: string[];
  platforms: string[];
  publisher: string | null;
}

export interface PatchBrief {
  id: string;
  title: string;
}

export interface Install {
  id: number;
  gameId: number;
  name: string;
  releaseId: string | null;
  exePath: string;
  workingDir: string;
  launchArgs: string;
  runner: Runner;
  /** null = shared prefix */
  prefixPath: string | null;
  protonPath: string | null;
  japaneseLocale: boolean;
  env: Record<string, string>;
  extraArgs: string;
  archived: boolean;
  dateAdded: string;
  platform: InstallPlatform;
  /** The launcher isn't found on this computer (e.g. a library brought over from Linux) */
  /** Set when the install launches through Steam (0.5.0); it then needs no executable */
  steamAppId: number | null;
  exeMissing: boolean;
  playtimeS: number;
  lastPlayed: string | null;
  playCount: number;
  /** Linked release, if it's in the VNDB cache */
  release: ReleaseBrief | null;
  /** Patch releases applied to this install */
  patches: PatchBrief[];
}

export interface TagInfo {
  name: string;
  rating: number;
  /** 0 none, 1 minor, 2 major */
  spoiler: number;
  /** VNDB category: "cont" content, "ero" sexual content, "tech" technical */
  category: "cont" | "ero" | "tech" | string;
}

export interface LibraryTag {
  name: string;
  category: string;
  /** Library games with this tag */
  count: number;
}

export interface StaffGroup {
  role: string;
  people: { id: string; name: string; original: string | null; note: string | null }[];
}

export interface GameDetail extends GameSummary {
  notes: string;
  /** My score ×10 like VNDB (10–100: 7.5 = 75), or null. */
  vote: number | null;
  /** YYYY-MM-DD */
  started: string | null;
  finished: string | null;
  lengthMinutes: number | null;
  olang: string | null;
  /** Safe HTML from VNDB BBCode (rendered in Rust) */
  descriptionHtml: string | null;
  tags: TagInfo[];
  developers: string[];
  staff: StaffGroup[];
  /** When the VNDB data was last fetched */
  fetchedAt: string | null;
  defaultInstallId: number | null;
  lastInstallId: number | null;
  /** Default → last picked → first active */
  selectedInstallId: number | null;
  /** Active first, then archived */
  installs: Install[];
  /** Platforms of owned releases (info-bar fallback when there are no installs) */
  ownedPlatforms: string[];
  /** Languages of owned releases: the info bar's Language when no install is selected */
  ownedLanguages: string[];
  /** Platforms of all the VN's releases (no patches): Platform's last fallback. */
  vnPlatforms: string[];
  /** Counted playtime and sessions with no install (manual sessions entered without one). */
  unassignedPlaytimeS: number;
  unassignedPlayCount: number;
}

/** A play session as the Sessions dialog lists it (schema v8). */
export interface SessionInfo {
  id: number;
  installId: number | null;
  installName: string | null;
  /** RFC 3339 UTC */
  startedAt: string;
  endedAt: string | null;
  durationS: number;
  status: "running" | "ok" | "recovered" | "failed";
  /** Entered by hand (played elsewhere), not tracked */
  manual: boolean;
  /** Set when the user changed the session */
  editedAt: string | null;
  error: string | null;
}

/** The system tray (0.3.0, Settings → Window). */
export interface TrayStatus {
  /** The tray icon exists */
  active: boolean;
  /** Why it couldn't be created (e.g. the tray library is missing) */
  error: string | null;
  /** Minimize-to-tray can't work here (Wayland) */
  minimizeUnsupported: boolean;
}

/** A manual session or an edit, as sent to the backend. */
export interface SessionInput {
  /** RFC 3339 UTC */
  startedAt: string;
  durationS: number;
  installId: number | null;
}

export interface GameUpdate {
  title: string;
  originalTitle: string | null;
  notes: string;
}

export interface InstallUpdate {
  name: string;
  exePath: string;
  workingDir: string;
  launchArgs: string;
  runner: Runner;
  prefixMode: PrefixMode;
  japaneseLocale: boolean;
  /** Omitted/null: keep it, or re-detect when the executable changed */
  platform?: InstallPlatform | null;
  /** Required for prefixMode "custom" */
  prefixPath?: string | null;
  /** umu PROTONPATH; omitted keeps it, "" resets to GE-Proton */
  protonPath?: string | null;
  /** Omitted keeps the install's env */
  env?: Record<string, string> | null;
  /** Wrapper command (e.g. gamemoderun); omitted keeps it */
  extraArgs?: string | null;
  /** Steam app ID or store link, as typed; omitted keeps it, "" makes it a normal install again */
  steamApp?: string | null;
}

export interface DepCheck {
  id: string;
  name: string;
  ok: boolean;
  detail: string;
  /** Command to run when missing */
  fix: string | null;
  optional: boolean;
  /** Where to get it when missing (tools without a distribution package, e.g. umu-launcher) */
  link: string | null;
}

export interface ProtonOption {
  /** PROTONPATH value: a name umu downloads, or a folder */
  value: string;
  label: string;
}

export interface ScanCandidate {
  exePath: string;
  suggestedTitle: string;
  relativePath: string;
  sizeBytes: number;
  recommended: boolean;
  alreadyAdded: boolean;
}

/** A cached release of a library game that VNDB links to a Steam app */
export interface SteamMatch {
  gameId: number;
  gameTitle: string;
  releaseId: string;
  releaseTitle: string;
}

/** One game found in Steam's libraries ("Find Steam games…", 0.5.0) */
export interface SteamFound {
  appId: number;
  name: string;
  installDir: string;
  /** false while Steam is still downloading it */
  installed: boolean;
  platform: InstallPlatform;
  /** The game that already has an install for this app */
  addedGameId: number | null;
  matches: SteamMatch[];
}

export interface SteamScan {
  steamFound: boolean;
  apps: SteamFound[];
}

export interface SteamImport {
  appId: number;
  title: string;
  gameId: number | null;
  releaseId: string | null;
  platform: InstallPlatform;
}

export interface ScanImport {
  exePath: string;
  title: string;
  gameId: number | null;
}

export interface BackupInfo {
  fileName: string;
  createdAt: string;
  reason: string;
  sizeBytes: number;
  schemaVersion: number | null;
}

export interface AppInfo {
  dataDir: string;
  dbPath: string;
  backupsDir: string;
  schemaVersion: number;
  devBuild: boolean;
}

// ── Moving a library between computers (Phase 6) ─────────────────────────────

/** What an import changed to fit this system (src-tauri/src/migrate.rs). */
export interface Adapted {
  /** Active installs whose launcher isn't found here */
  missingInstalls: number;
}

export interface BackupImport extends Adapted {
  games: number;
}

/** "Fix install paths": paths under `from` move under `to`. */
export interface RemapRule {
  from: string;
  to: string;
}

export interface RemapRow {
  installId: number;
  gameId: number;
  gameTitle: string;
  name: string;
  exePath: string;
  /** Where the rules put it; null: no rule matches */
  newExePath: string | null;
  /** The launcher exists there; only these move */
  found: boolean;
}

// ── VNDB (Phase 3a) ───────────────────────────────────────────────────────────

/** VNDB rlist status: 0 Unknown, 1 Pending, 2 Obtained, 3 On loan, 4 Deleted; null = not on my list */
export type OwnStatus = 0 | 1 | 2 | 3 | 4 | null;

export interface Ownership {
  status: OwnStatus;
  obtainedFromStore: string | null;
  obtainedFromUrl: string | null;
  notes: string;
  /** null unknown, 0 DRM-free, 1 DRM */
  drm: 0 | 1 | null;
  drmNote: string;
}

export interface ReleaseLang {
  lang: string;
  title: string | null;
  mtl: boolean;
  main: boolean;
}

export interface ExtLink {
  url: string;
  label: string;
  /** VNDB site key, e.g. "jastusa", "steam" */
  name: string;
}

export interface ReleaseInfo {
  id: string;
  title: string;
  alttitle: string | null;
  released: string | null;
  minage: number | null;
  patch: boolean;
  freeware: boolean;
  official: boolean;
  uncensored: boolean | null;
  hasEro: boolean;
  languages: ReleaseLang[];
  platforms: string[];
  rtype: "complete" | "partial" | "trial" | string;
  producers: { name: string; developer: boolean; publisher: boolean }[];
  extlinks: ExtLink[];
  pkgfront: ImageRef | null;
  ownership: Ownership | null;
  installIds: number[];
  appliedTo: number[];
}

export interface ReleasesData {
  vnId: string | null;
  olang: string | null;
  myLanguages: string[];
  releases: ReleaseInfo[];
}

export interface CharacterInfo {
  id: string;
  name: string;
  original: string | null;
  role: "main" | "primary" | "side" | "appears" | string;
  spoiler: number;
  image: ImageRef | null;
  descriptionHtml: string | null;
  aliases: string[];
  traits: { group: string; name: string; spoiler: number }[];
  sex: string | null;
  age: number | null;
  birthday: string | null;
  height: number | null;
  bloodType: string | null;
}

export interface SearchHit {
  id: string;
  title: string;
  alttitle: string | null;
  released: string | null;
  developers: string[];
  imageUrl: string | null;
  imageSexual: number;
  rating: number | null;
  inLibrary: number | null;
}

/** A VN from "Add from VNDB…" and the library game it is (now) in. */
export interface AddedVn {
  vnId: string;
  gameId: number;
  title: string;
  /** Was already in the library (left unchanged). */
  existed: boolean;
}

export interface AddVnsResult {
  added: AddedVn[];
  /** IDs VNDB doesn't know. */
  notFound: string[];
}

export interface VndbProgress {
  stage: "vn" | "releases" | "characters" | "staff" | "images" | "done" | "cancelled" | "error";
  done: number;
  total: number;
  message: string;
}

// ── Play sessions (Phase 4) ───────────────────────────────────────────────────

export interface RunningInfo {
  sessionId: number;
  gameId: number;
  installId: number;
  startedAt: string;
  /** Launched; Wine/Proton still preparing, game not seen yet */
  waiting: boolean;
  /** Playtime counted so far, sleep left out (0.3.1) */
  playedS: number;
  /** Launched through Steam: Stop closes the game at once */
  steam: boolean;
}

export interface SessionEvent {
  sessionId: number;
  gameId: number;
  installId: number;
  state: "running" | "ended";
  status: "running" | "ok" | "failed" | "recovered";
  startedAt: string;
  durationS: number;
  waiting: boolean;
  message: string | null;
  /** Playtime counted so far, sleep left out (0.3.1) */
  playedS: number;
  /** Launched through Steam: Stop closes the game at once */
  steam: boolean;
}

// ── VNDB account sync (3b) ───────────────────────────────────────────────────

export interface ListFields {
  vote: number | null;
  started: string | null;
  finished: string | null;
}

export interface TokenStorage {
  /** "keyring", "session" (memory only: no keyring) or "none" */
  kind: "keyring" | "session" | "none";
  keyringError: string | null;
}

export interface VndbAccount {
  connected: boolean;
  userId: string | null;
  username: string | null;
  permissions: string[];
  storage: TokenStorage;
  lastImport: string | null;
}

export interface ImportChange {
  /** "vote" | "started" | "finished" | "notes" | "labels" | "release:<rid>" */
  key: string;
  label: string;
  local: string | null;
  remote: string | null;
  conflict: boolean;
}

export interface ImportGameDiff {
  gameId: number;
  title: string;
  vnId: string;
  changes: ImportChange[];
}

export interface ImportSuggestion {
  gameId: number;
  gameTitle: string;
  vnId: string;
  vnTitle: string;
  confidence: number;
  source: "list" | "search";
  accept: boolean;
}

export interface ImportNewVn {
  vnId: string;
  title: string;
  alttitle: string | null;
  labels: string[];
  vote: number | null;
  add: boolean;
}

export interface ImportPreview {
  username: string | null;
  listSize: number;
  matched: ImportGameDiff[];
  upToDate: number;
  conflicts: ImportGameDiff[];
  suggestions: ImportSuggestion[];
  notInLibrary: ImportNewVn[];
}

export interface ImportDecisions {
  /** "<gameId>:<key>" for each change taken from VNDB */
  takeRemote: string[];
  matches: { gameId: number; vnId: string }[];
  add: string[];
}

export interface ImportSummary {
  updated: number;
  matched: number;
  added: number;
  fetch: string[];
}

// ── My Stats (Phase 8) ───────────────────────────────────────────────────────

export interface StatsGame {
  id: number;
  title: string;
  vndbId: string | null;
  cover: ImageRef | null;
  minAge: number | null;
  /** My score ×10 (10–100) */
  vote: number | null;
  started: string | null;
  finished: string | null;
  /** VNDB rating ×10 */
  rating: number | null;
  lengthMinutes: number | null;
  released: string | null;
  olang: string | null;
  developers: string[];
  labels: string[];
  playtimeS: number;
  playCount: number;
  installCount: number;
  dateAdded: string;
}

export interface StatsSession {
  gameId: number;
  /** RFC 3339 UTC */
  start: string;
  durationS: number;
  /** Entered by hand, not tracked (absent in friends' data) */
  manual?: boolean;
}

export interface StatsRelease {
  releaseId: string;
  title: string | null;
  status: number;
  store: string | null;
  /** Readable store name from VNDB's extlink labels ("jastusa" → its label), if known */
  storeLabel: string | null;
  languages: string[];
  platforms: string[];
  gameIds: number[];
}

export interface StatsTag {
  gameId: number;
  name: string;
  category: "cont" | "ero" | "tech";
  spoiler: number;
  rating: number;
}

export interface StatsStaff {
  gameId: number;
  staffId: string;
  name: string;
  role: string;
}

export interface StatsData {
  games: StatsGame[];
  sessions: StatsSession[];
  releases: StatsRelease[];
  tags: StatsTag[];
  staff: StatsStaff[];
  /** Local label name → VNDB label ID where linked */
  labelIds: Record<string, number>;
  now: string;
}

// ── VNDB write-back (3c) ─────────────────────────────────────────────────────

/** A saved local edit that may be written back to VNDB. */
export type WriteChange =
  | { kind: "vote"; gameId: number; vote: number | null }
  | { kind: "started"; gameId: number; date: string | null }
  | { kind: "finished"; gameId: number; date: string | null }
  | { kind: "labels"; gameId: number; added: string[]; removed: string[] }
  | { kind: "release"; releaseId: string; status: number | null };

export interface PlannedWrite {
  /** One-time ID: only these can be sent */
  id: string;
  method: "PATCH" | "DELETE";
  path: string;
  body: unknown;
  summary: string[];
  outboxId: number | null;
}

/** `vndb_write_plan`: writes to confirm, plus edits that can't be sent (one line each,
 *  e.g. a cleared date: VNDB's API can't clear dates). */
export interface WritePlan {
  writes: PlannedWrite[];
  notSent: string[];
}

export interface WriteResult {
  id: string;
  ok: boolean;
  error: string | null;
  outboxId: number | null;
}

export interface OutboxItem {
  id: number;
  method: string;
  path: string;
  body: unknown;
  summary: string[];
  createdAt: string;
  lastError: string | null;
}

/** A difference between Choumai and my VNDB list, with the write that would fix VNDB. */
export interface PendingChange {
  gameId: number;
  title: string;
  vnId: string;
  key: string;
  label: string;
  /** Choumai's value (sent) */
  local: string | null;
  /** VNDB's current value */
  remote: string | null;
  change: WriteChange;
  /** Ticked by default; clearing something on VNDB starts unticked */
  suggested: boolean;
  /** Why it can't be sent (a cleared date: VNDB's API can't clear dates); not tickable */
  blocked: string | null;
}

// ── Friends (Phase 9) ────────────────────────────────────────────────────────

/** A friend: a VNDB user whose public list is cached locally (read without any token). */
/** A Choumai data folder that can be imported (src-tauri/src/import.rs). */
export interface LibraryImportSource {
  path: string;
  games: number;
  installs: number;
  schema: number;
  dbBytes: number;
  imagesBytes: number;
  backupsBytes: number;
  logsBytes: number;
  prefixesBytes: number;
}

export interface LibraryImportSummary extends Adapted {
  games: number;
  files: number;
  bytes: number;
  prefixes: boolean;
}

export interface FriendInfo {
  id: number;
  /** u123 */
  userId: string;
  username: string;
  addedAt: string;
  /** Last successful refresh */
  fetchedAt: string | null;
  /** Why the last refresh failed (the cached list is kept) */
  fetchError: string | null;
  entries: number;
  scored: number;
  releases: number;
  /** One of my own VNDB accounts (added before that was refused) */
  isMe: boolean;
}

export interface FriendFetch {
  friend: FriendInfo;
  /** The list couldn't be (re)fetched */
  error: string | null;
}
