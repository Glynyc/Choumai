// Run with `npm run test:ui`. Local times depend on the zone; pin one with DST rules.
process.env.TZ = "Europe/Berlin";

import { test } from "node:test";
import assert from "node:assert/strict";
import { badges, blankForm, formFromSession, toInput, visibleSessions } from "./sessionForm.ts";
import type { SessionInfo } from "./types.ts";

const NOW = new Date("2026-06-01T12:00:00Z");

function session(p: Partial<SessionInfo>): SessionInfo {
  return {
    id: 1,
    installId: 3,
    installName: "Lanterns",
    startedAt: "2026-05-01T10:00:00Z",
    endedAt: "2026-05-01T11:30:00Z",
    durationS: 5400,
    status: "ok",
    manual: false,
    editedAt: null,
    error: null,
    ...p,
  };
}

test("a local date and time become a UTC start (summer and winter time)", () => {
  const summer = toInput({ date: "2026-05-01", time: "12:00", hours: 1, minutes: 30, installId: null }, NOW);
  assert.deepEqual(summer, { ok: true, input: { startedAt: "2026-05-01T10:00:00Z", durationS: 5400, installId: null } });
  const winter = toInput({ date: "2026-01-10", time: "", hours: 0, minutes: 45, installId: 3 }, NOW);
  assert.deepEqual(winter, { ok: true, input: { startedAt: "2026-01-10T11:00:00Z", durationS: 2700, installId: 3 } });
});

test("bad input is refused with a reason", () => {
  const f = { date: "2026-05-01", time: "12:00", hours: 1, minutes: 0, installId: null };
  const err = (p: object) => {
    const r = toInput({ ...f, ...p }, NOW);
    assert.equal(r.ok, false);
    return r.ok ? "" : r.error;
  };
  assert.match(err({ date: "" }), /date/);
  assert.match(err({ date: "2026-02-30" }), /date/);
  assert.match(err({ time: "25" }), /time/);
  assert.match(err({ hours: 0, minutes: 0 }), /1 minute and 24 hours/);
  assert.match(err({ hours: 24, minutes: 1 }), /1 minute and 24 hours/);
  assert.match(err({ hours: 1.5 }), /whole/);
  assert.match(err({ date: "2026-06-01", time: "13:30" }), /future/);
  // Ending within the minute of slack is fine (the backend allows the same).
  assert.equal(toInput({ ...f, date: "2026-06-01", time: "13:00" }, NOW).ok, true);
});

test("editing starts from the session's local start and duration", () => {
  assert.deepEqual(formFromSession(session({})), { date: "2026-05-01", time: "12:00", hours: 1, minutes: 30, installId: 3 });
  // Round trip.
  const back = toInput(formFromSession(session({ installId: null })), NOW);
  assert.deepEqual(back, { ok: true, input: { startedAt: "2026-05-01T10:00:00Z", durationS: 5400, installId: null } });
  assert.deepEqual(blankForm(7, NOW), { date: "2026-06-01", time: "12:00", hours: 1, minutes: 0, installId: 7 });
});

test("badges and the failed filter", () => {
  assert.deepEqual(badges(session({ manual: true, editedAt: "x" })), ["Manual", "Edited"]);
  assert.deepEqual(badges(session({ status: "recovered" })), ["Recovered"]);
  assert.deepEqual(badges(session({})), []);
  const list = [session({ id: 1 }), session({ id: 2, status: "failed" })];
  assert.deepEqual(visibleSessions(list, false).map((s) => s.id), [1]);
  assert.deepEqual(visibleSessions(list, true).map((s) => s.id), [1, 2]);
});
