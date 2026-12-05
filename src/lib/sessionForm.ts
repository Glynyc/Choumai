// The Sessions dialog's form (0.3.0): a session entered or edited as local date, start time
// and duration, converted to what the backend stores (UTC start + seconds). Pure, tested in
// sessionForm.test.ts.
import type { SessionInfo, SessionInput } from "./types";

export interface SessionForm {
  /** Local date, YYYY-MM-DD */
  date: string;
  /** Local time, HH:MM */
  time: string;
  hours: number;
  minutes: number;
  /** null: no install ("played elsewhere") */
  installId: number | null;
}

/** Same limits as the backend (`db/sessions.rs`). */
export const MIN_S = 60;
export const MAX_S = 24 * 3600;

/** A manual session starts at noon unless a time is given, so it stays on its day. */
export const DEFAULT_TIME = "12:00";

const pad = (n: number) => String(n).padStart(2, "0");

export function localDate(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** A blank form for a new manual session: today, noon, 1 hour. */
export function blankForm(installId: number | null, now = new Date()): SessionForm {
  return { date: localDate(now), time: DEFAULT_TIME, hours: 1, minutes: 0, installId };
}

/** The form for editing an existing session (its local start, its duration). */
export function formFromSession(s: SessionInfo): SessionForm {
  const d = new Date(s.startedAt);
  const min = Math.max(0, Math.round(s.durationS / 60));
  return {
    date: localDate(d),
    time: `${pad(d.getHours())}:${pad(d.getMinutes())}`,
    hours: Math.floor(min / 60),
    minutes: min % 60,
    installId: s.installId,
  };
}

/** The form as backend input, or the reason it can't be saved. */
export function toInput(f: SessionForm, now = new Date()): { ok: true; input: SessionInput } | { ok: false; error: string } {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(f.date)) return { ok: false, error: "Pick a date." };
  const time = f.time || DEFAULT_TIME;
  if (!/^\d{2}:\d{2}$/.test(time)) return { ok: false, error: "That start time isn't valid." };
  const [y, mo, d] = f.date.split("-").map(Number);
  const [h, mi] = time.split(":").map(Number);
  const start = new Date(y, mo - 1, d, h, mi);
  if (Number.isNaN(start.getTime()) || start.getDate() !== d) return { ok: false, error: "That date isn't valid." };
  const hours = Number(f.hours) || 0;
  const minutes = Number(f.minutes) || 0;
  if (hours < 0 || minutes < 0 || !Number.isInteger(hours) || !Number.isInteger(minutes)) {
    return { ok: false, error: "Enter the duration in whole hours and minutes." };
  }
  const durationS = (hours * 60 + minutes) * 60;
  if (durationS < MIN_S || durationS > MAX_S) return { ok: false, error: "A session lasts between 1 minute and 24 hours." };
  if (start.getTime() + durationS * 1000 > now.getTime() + 60_000) return { ok: false, error: "That session would end in the future." };
  return { ok: true, input: { startedAt: start.toISOString().replace(/\.\d{3}Z$/, "Z"), durationS, installId: f.installId } };
}

/** Badge texts for a session row, in display order. */
export function badges(s: SessionInfo): string[] {
  const out: string[] = [];
  if (s.manual) out.push("Manual");
  if (s.editedAt) out.push("Edited");
  if (s.status === "recovered") out.push("Recovered");
  if (s.status === "failed") out.push("Failed");
  if (s.status === "running") out.push("Running");
  return out;
}

/** Sessions the list shows: failed ones only on request. */
export function visibleSessions(list: SessionInfo[], showFailed: boolean): SessionInfo[] {
  return showFailed ? list : list.filter((s) => s.status !== "failed");
}
