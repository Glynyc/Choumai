export function formatPlaytime(seconds: number): string {
  const min = Math.round(seconds / 60);
  if (min <= 0) return seconds > 0 ? "<1m" : "Never played";
  const h = Math.floor(min / 60);
  const m = min % 60;
  if (h === 0) return `${m}m`;
  return m === 0 ? `${h}h` : `${h}h ${m}m`;
}

/** Chart values: whole hours from 1 h on, else minutes. The month chart's manual note uses the same
 *  rounding, so "6h · incl. 6h manual" never disagrees with itself. */
export function formatHoursShort(seconds: number): string {
  if (seconds <= 0) return "0";
  return seconds >= 3600 ? `${Math.round(seconds / 3600)}h` : formatPlaytime(seconds);
}

/** A "YYYY-MM" month as "Dec '26" (never "Dec 26", which reads like a day). */
export function formatMonthShort(month: string): string {
  const y = Number(month.slice(0, 4));
  const m = Number(month.slice(5, 7));
  const name = new Date(y, m - 1, 1).toLocaleDateString(undefined, { month: "short" });
  return `${name} '${String(y % 100).padStart(2, "0")}`;
}

export function formatDate(iso?: string | null): string {
  if (!iso) return "—";
  // VNDB partial dates: "2004", "2004-10", "TBA".
  if (/^\d{4}$/.test(iso) || iso === "TBA") return iso;
  if (/^\d{4}-\d{2}$/.test(iso)) {
    const [y, m] = iso.split("-").map(Number);
    return new Date(y, m - 1, 1).toLocaleDateString(undefined, { year: "numeric", month: "short" });
  }
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
}

export function formatDateTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

export function formatRelative(iso?: string | null): string {
  if (!iso) return "Never";
  const days = Math.floor((Date.now() - new Date(iso).getTime()) / 86_400_000);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  if (days < 30) return `${days} days ago`;
  return formatDate(iso);
}

/** VNDB's length buckets, based on length in minutes. */
export function formatLength(min?: number | null): string {
  if (!min) return "Unknown";
  const h = min / 60;
  const bucket = h < 2 ? "Very short" : h < 10 ? "Short" : h < 30 ? "Medium" : h < 50 ? "Long" : "Very long";
  return `${bucket} (~${Math.round(h)}h)`;
}

export function formatRating(r?: number | null): string {
  return r ? (r / 10).toFixed(2) : "—";
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}

const LANGS: Record<string, string> = {
  ja: "Japanese",
  en: "English",
  zh: "Chinese",
  "zh-Hans": "Chinese (Simplified)",
  "zh-Hant": "Chinese (Traditional)",
  ko: "Korean",
  es: "Spanish",
  de: "German",
  fr: "French",
  ru: "Russian",
  it: "Italian",
  "pt-br": "Portuguese (Brazil)",
  vi: "Vietnamese",
  "pt-pt": "Portuguese",
  pl: "Polish",
  id: "Indonesian",
  th: "Thai",
  uk: "Ukrainian",
  tr: "Turkish",
  ar: "Arabic",
  cs: "Czech",
  hu: "Hungarian",
  nl: "Dutch",
  sv: "Swedish",
  fi: "Finnish",
  ca: "Catalan",
  he: "Hebrew",
  el: "Greek",
  ro: "Romanian",
  bg: "Bulgarian",
  ms: "Malay",
  fa: "Persian",
  hr: "Croatian",
  da: "Danish",
  no: "Norwegian",
  sk: "Slovak",
  lt: "Lithuanian",
  la: "Latin",
  eo: "Esperanto",
};

const PLATFORMS: Record<string, string> = {
  win: "Windows", lin: "Linux", mac: "macOS", web: "Web", and: "Android", ios: "iOS", swi: "Switch",
  ps1: "PlayStation", ps2: "PS2", ps3: "PS3", ps4: "PS4", ps5: "PS5", psp: "PSP", psv: "PS Vita",
  xb1: "Xbox One", xb3: "Xbox 360", xbo: "Xbox", xxs: "Xbox Series", nds: "Nintendo DS", n3d: "Nintendo 3DS",
  wii: "Wii", wiu: "Wii U", gba: "Game Boy Advance", gbc: "Game Boy Color", dvd: "DVD player", bdp: "Blu-ray player",
  dos: "DOS", p98: "PC-98", p88: "PC-88", x68: "X68000", fmt: "FM Towns", msx: "MSX", drc: "Dreamcast",
  sat: "Saturn", pce: "PC Engine", sfc: "Super Famicom", fm7: "FM-7", tdo: "3DO", vnd: "VNDS", mob: "Mobile", oth: "Other",
};

export function platformName(code?: string | null): string {
  if (!code) return "Unknown platform";
  return PLATFORMS[code] ?? code;
}

/** A short list for one-row places like the info bar: the first `max` names, then "+N";
 *  `title` holds the whole list for a tooltip (empty when nothing was cut). */
export function shortList(names: string[], max = 3): { text: string; title: string } {
  if (names.length <= max) return { text: names.join(", "), title: "" };
  return { text: `${names.slice(0, max).join(", ")} +${names.length - max}`, title: names.join(", ") };
}

export function languageName(code?: string | null): string {
  if (!code) return "Unknown";
  return LANGS[code] ?? code;
}

/** Last path segment, for showing an exe path compactly. */
export function baseName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

export const isWindowsExe = (path: string) => /\.(exe|bat)$/i.test(path);
