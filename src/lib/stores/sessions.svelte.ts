// Running games and play-session events from the tracker (Phase 4).
import { listen } from "@tauri-apps/api/event";
import { api, errorText } from "../api";
import type { RunningInfo, SessionEvent } from "../types";
import { library } from "./library.svelte";
import { ui } from "./ui.svelte";

class Sessions {
  /** By game id. */
  running = $state<Record<number, RunningInfo>>({});
  /** Why the last launch of a game failed (shown under LAUNCH until the next try). */
  failures = $state<Record<number, string>>({});
  /** Bumped when a session ends, so open views reload playtime. */
  version = $state(0);
  /** Ticks every second while something runs, for elapsed-time displays. */
  now = $state(Date.now());
  #timer: ReturnType<typeof setInterval> | undefined;

  async init() {
    try {
      for (const r of await api.runningSessions()) this.running[r.gameId] = r;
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
      this.running[e.gameId] = {
        sessionId: e.sessionId,
        gameId: e.gameId,
        installId: e.installId,
        startedAt: e.startedAt,
        waiting: e.waiting,
      };
    } else {
      delete this.running[e.gameId];
      if (e.status === "failed" && e.message) {
        this.failures[e.gameId] = e.message;
        ui.toast(e.message.split("\n")[0], "error");
      }
      this.version++;
      library.refresh();
    }
    this.#syncTimer();
  }

  forGame(gameId: number): RunningInfo | null {
    return this.running[gameId] ?? null;
  }

  /** Seconds since the game's session started. */
  elapsed(r: RunningInfo): number {
    return Math.max(0, Math.floor((this.now - Date.parse(r.startedAt)) / 1000));
  }

  async launch(gameId: number, installId: number) {
    delete this.failures[gameId];
    try {
      const r = await api.launchInstall(installId);
      this.running[r.gameId] = r;
      this.#syncTimer();
    } catch (e) {
      this.failures[gameId] = errorText(e);
    }
  }

  async stop(sessionId: number) {
    try {
      await api.stopSession(sessionId);
      ui.toast("Asked the game to close. It will be forced to quit in 5 seconds if it doesn't.");
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }
}

export const sessions = new Sessions();
