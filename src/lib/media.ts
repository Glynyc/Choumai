// Cached VNDB images and the NSFW blur.
import { convertFileSrc } from "@tauri-apps/api/core";
import type { ImageRef } from "./types";

/** Local file via the asset protocol; null if not downloaded yet (we never hotlink covers). */
export function imageSrc(img: ImageRef | null | undefined): string | null {
  if (!img?.localPath) return null;
  // Dev mock backend only: generated covers as data: URLs (real paths are files).
  if (import.meta.env.DEV && img.localPath.startsWith("data:")) return img.localPath;
  try {
    return convertFileSrc(img.localPath);
  } catch {
    return null; // outside Tauri (e.g. the ?mock dev backend)
  }
}

export { coverBlur, shouldBlur, type BlurPrefs } from "./blur";
