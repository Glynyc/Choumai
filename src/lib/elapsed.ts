// The "Running · …" time of a game (0.3.1).
//
// The tracker counts playtime as the time the game was actually seen, leaving out sleep and
// clock jumps, and reports it as `playedS` (on launch, on reattach, when the game appears
// after a Wine/Proton wait, and after a skipped gap). Between reports the UI counts on from
// when it received the last one. Counting from the session's start instead showed
// "Running · 8 h" after a night with the lid closed.

/** Seconds to show: the last reported playtime plus the time since it was received. */
export function runningElapsed(playedS: number, receivedAtMs: number, nowMs: number): number {
  const since = Math.max(0, nowMs - receivedAtMs);
  return Math.max(0, Math.floor(playedS + since / 1000));
}
