// NSFW blur rules (pure, tested in blur.test.ts).

export interface BlurPrefs {
  /** Blur by VNDB's per-image rating. */
  enabled: boolean;
  /** Blur images whose VNDB `sexual` average is at least this (0–2). */
  threshold: number;
  /** Also blur covers of 18+ games (release age rating), whatever the image's own rating. */
  adultCovers: boolean;
}

export function shouldBlur(img: { sexual: number } | null | undefined, prefs: Pick<BlurPrefs, "enabled" | "threshold">): boolean {
  return !!img && prefs.enabled && img.sexual >= prefs.threshold;
}

/** Why a game's cover is blurred, or null. `minAge` is the game's age rating (VNDB minage). */
export function coverBlur(img: { sexual: number } | null | undefined, minAge: number | null | undefined, prefs: BlurPrefs): "nsfw" | "18+" | null {
  if (!img) return null;
  if (shouldBlur(img, prefs)) return "nsfw";
  if (prefs.adultCovers && (minAge ?? 0) >= 18) return "18+";
  return null;
}
