// VNDB display preferences and the background refresh job's progress.
import { listen } from "@tauri-apps/api/event";
import { api, errorText } from "../api";
import type { BlurPrefs } from "../media";
import type { VndbProgress } from "../types";
import { ui } from "./ui.svelte";

class Vndb {
  blur = $state<BlurPrefs>({ enabled: true, threshold: 1, adultCovers: false });
  /** 0 hide all spoilers, 1 show minor, 2 show all */
  spoilerLevel = $state(0);
  /** Comma-separated language codes (the VN's original language is added per game). */
  myLanguages = $state("en");
  /** Hide VNDB's "Sexual content" tag group (Info tab and the library tag filter). */
  hideSexualTags = $state(false);

  progress = $state<VndbProgress | null>(null);
  running = $state(false);
  /** Bumped when a refresh finishes, so open views reload. */
  version = $state(0);

  async init() {
    try {
      const s = await api.getSettings();
      if (s.nsfw_blur) this.blur.enabled = s.nsfw_blur !== "false";
      if (s.nsfw_threshold) this.blur.threshold = Number(s.nsfw_threshold) || 1;
      if (s.blur_adult_covers) this.blur.adultCovers = s.blur_adult_covers === "true";
      if (s.spoiler_level) this.spoilerLevel = Math.min(2, Math.max(0, Number(s.spoiler_level) || 0));
      if (s.my_languages) this.myLanguages = s.my_languages;
      if (s.hide_sexual_tags) this.hideSexualTags = s.hide_sexual_tags === "true";
      this.running = await api.vndbJobRunning();
    } catch {
      // Defaults are fine.
    }
    try {
      await listen<VndbProgress>("vndb-progress", (e) => this.#onProgress(e.payload));
    } catch {
      // Not running inside Tauri (the ?mock dev backend).
    }
  }

  #onProgress(p: VndbProgress) {
    this.progress = p;
    const finished = p.stage === "done" || p.stage === "cancelled" || p.stage === "error";
    this.running = !finished;
    if (!finished) return;
    this.version++;
    if (p.stage === "error") ui.toast(`VNDB refresh failed: ${p.message}`, "error");
    else if (p.message) ui.toast(p.message);
    else {
      // An image job that found nothing to download: nothing to report.
      this.progress = null;
      return;
    }
    setTimeout(() => {
      if (!this.running) this.progress = null;
    }, 2500);
  }

  async refresh(gameIds: number[] | null) {
    try {
      await api.vndbRefresh(gameIds);
      this.running = true;
      this.progress = { stage: "vn", done: 0, total: 0, message: "Starting VNDB refresh…" };
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  cancel() {
    api.vndbCancel().catch(() => {});
  }

  save(key: "nsfw_blur" | "nsfw_threshold" | "blur_adult_covers" | "spoiler_level" | "my_languages" | "hide_sexual_tags", value: string) {
    api.setSetting(key, value).catch((e) => ui.toast(errorText(e), "error"));
  }
}

export const vndb = new Vndb();
