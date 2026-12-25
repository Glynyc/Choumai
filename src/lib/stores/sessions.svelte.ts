// Running games and play-session events from the tracker (Phase 4).
import { listen } from "@tauri-apps/api/event";
import { api, errorText } from "../api";
import type { RunningInfo, SessionEvent } from "../types";
import { runningElapsed } from "../elapsed";
import { library } from "./library.svelte";
import { ui } from "./ui.svelte";

/** How long after Stop the UI offers "Force close". */
export const FORCE_AFTER_MS = 5000;

class Sessions {
  /** By game id. */
  running = $state<Record<number, RunningInfo>>({});
  /** Why the last launch of a game failed (shown under LAUNCH until the next try). */
  failures = $state<Record<number, string>>({});
  /** By session id: when Stop was pressed (ms). Cleared when the session ends. */
  stopping = $state<Record<number, number>>({});
  /** Bumped when a session ends, so open views reload playtime. */
  version = $state(0);
  /** By session id: when its `playedS` was received (ms), for `elapsed`. */
  #received: Record<number, number> = {};
  /** Ticks every second while something runs, for elapsed-time displays. */
  now = $state(Date.now());
  #timer: ReturnType<typeof setInterval> | undefined;

  async init() {
    try {
      for (const r of await api.runningSessions()) this.#set(r);
      this.#syncTimer();
      await listen<SessionEvent>("session-changed", (e) => this.#onEvent(e.payload));
    } catch {
      // Not running inside Tauri (the ?mock dev backend).
    }
  }

  #syncTimer() {
    const any = Object.keys(this.running).length > 0;
    if (any && !this.#timer) this.#timer = setInterval(() => (this.now = Date.now()), 1000);
    if (!any && this.#timer) {
      clearInterval(this.#timer);
      this.#timer = undefined;
    }
  }

  #onEvent(e: SessionEvent) {
    if (e.state === "running") {
      this.#set({
        sessionId: e.sessionId,
        gameId: e.gameId,
        installId: e.installId,
        startedAt: e.startedAt,
        waiting: e.waiting,
        playedS: e.playedS,
        steam: e.steam,
      });
    } else {
      delete this.running[e.gameId];
      delete this.#received[e.sessionId];
      delete this.stopping[e.sessionId];
      if (e.status === "failed" && e.message) {
        this.failures[e.gameId] = e.message;
        ui.toast(e.message.split("\n")[0], "error");
      }
      this.version++;
      library.refresh();
    }
    this.#syncTimer();
  }

  #set(r: RunningInfo) {
    this.#received[r.sessionId] = Date.now();
    this.running[r.gameId] = r;
  }

  forGame(gameId: number): RunningInfo | null {
    return this.running[gameId] ?? null;
  }

  /** Playtime of the running session so far (sleep left out; see `runningElapsed`). */
  elapsed(r: RunningInfo): number {
    return runningElapsed(r.playedS ?? 0, this.#received[r.sessionId] ?? this.now, this.now);
  }

  async launch(gameId: number, installId: number) {
    delete this.failures[gameId];
    try {
      const r = await api.launchInstall(installId);
      this.#set(r);
      this.#syncTimer();
    } catch (e) {
      this.failures[gameId] = errorText(e);
    }
  }

  /** Asks the game to close (Windows and Wine/Proton: WM_CLOSE; native Linux: SIGTERM). It may
   * show its own "Quit?" dialog, so nothing is forced on any platform: after FORCE_AFTER_MS the
   * UI offers Force close (`waitingToClose`). */
  async stop(sessionId: number) {
    try {
      await api.stopSession(sessionId);
      this.stopping[sessionId] = Date.now();
      this.#syncTimer();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  /** Ends the game at once (after Stop didn't close it). */
  async forceStop(sessionId: number) {
    try {
      await api.stopSession(sessionId, true);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  /** Stop was pressed and the game is still running. */
  isStopping(r: RunningInfo): boolean {
    return r.sessionId in this.stopping;
  }

  /** Stop was pressed over FORCE_AFTER_MS ago and the game is still running: offer Force close. */
  waitingToClose(r: RunningInfo): boolean {
    const t = this.stopping[r.sessionId];
    return t != null && this.now - t >= FORCE_AFTER_MS;
  }
}

export const sessions = new Sessions();
