<!--
  A cached VNDB image. Falls back to a generated cover (or an empty frame) when
  there's no downloaded file, the download failed, or the file won't load —
  never a broken-image icon. NSFW images are blurred per the setting.
-->
<script lang="ts">
  import { api, errorText } from "../lib/api";
  import { coverFor } from "../lib/covers";
  import { coverBlur, imageSrc } from "../lib/media";
  import { ui } from "../lib/stores/ui.svelte";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { ImageRef } from "../lib/types";

  let {
    title,
    image,
    lazy = true,
    generated = true,
    retry = false,
    minAge = null,
    revealed = false,
    onreveal,
  }: {
    title: string;
    image: ImageRef | null;
    lazy?: boolean;
    /** Show a generated cover when there's no real one (off for character pictures). */
    generated?: boolean;
    /** Show the error with a Retry button (not allowed inside other buttons, e.g. grid cards). */
    retry?: boolean;
    /** The game's age rating, for "Blur covers of 18+ games" (covers only). */
    minAge?: number | null;
    /** Shown unblurred on request (the modal's "Show image"). */
    revealed?: boolean;
    /** Offers a Show/Hide image toggle on a blurred cover (never inside buttons like grid cards). */
    onreveal?: () => void;
  } = $props();

  let loadFailed = $state(false);
  $effect(() => {
    image?.localPath;
    loadFailed = false;
  });

  const real = $derived(loadFailed ? null : imageSrc(image));
  const src = $derived(real ?? (generated ? coverFor(title) : null));
  /** Why it's blurred ("nsfw" | "18+"), whether or not it's currently revealed. */
  const reason = $derived(real ? coverBlur(image, minAge, vndb.blur) : null);
  const blurred = $derived(!!reason && !revealed);
  /** A real image exists on VNDB but we can't show it. */
  const problem = $derived(
    image && !real ? (loadFailed ? "The cached image file couldn't be loaded." : image.error) : null,
  );

  async function retryNow(e: MouseEvent) {
    e.stopPropagation();
    try {
      await api.vndbRetryImages();
      vndb.running = true;
      vndb.progress = { stage: "images", done: 0, total: 0, message: "Retrying image downloads…" };
    } catch (err) {
      ui.toast(errorText(err), "error");
    }
  }
</script>

{#if src}
  <!-- The frame clips the blur (edges never bleed) and, when blurred, is its own compositing
       layer, so neighbouring cards' hover lift/glow can't repaint it mid-animation. -->
  <span class="cover-frame" class:layer={blurred}>
    <img
      class="cover-img"
      class:blurred
      {src}
      alt=""
      loading={lazy ? "lazy" : "eager"}
      draggable="false"
      onerror={() => {
        if (real) loadFailed = true;
      }}
    />
  </span>
{/if}
{#if reason && onreveal}
  <button class="reveal" onclick={onreveal} title={reason === "18+" ? "Cover of an 18+ game" : "NSFW cover (VNDB image rating)"}>
    {revealed ? "Hide image" : "Show image"}
  </button>
{:else if blurred}<span class="nsfw">{reason === "18+" ? "18+" : "NSFW"}</span>{/if}
{#if problem}
  {#if retry}
    <span class="problem" title={problem}>
      Image unavailable
      <button class="retry" onclick={retryNow} disabled={vndb.running}>Retry</button>
    </span>
  {:else}
    <span class="warn" title={`Image unavailable: ${problem}`}>!</span>
  {/if}
{/if}

<style>
  /* Blur and the parent's dimming (--cover-dim, e.g. "Not installed") are two variables in
     one filter, so they stack instead of one overriding the other. Both unset → no filter. */
  .cover-frame {
    position: absolute;
    inset: 0;
    overflow: hidden;
    border-radius: inherit;
  }
  /* Own layer for blurred covers: promoted once, so hover animations elsewhere don't re-rasterise
     the blur (that showed as a dark edge flashing for a frame). */
  .cover-frame.layer {
    transform: translateZ(0);
    will-change: transform;
    backface-visibility: hidden;
    isolation: isolate;
  }
  .cover-img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    filter: var(--cover-blur,) var(--cover-dim,);
  }
  /* Scaled up inside the clipping frame so the blur's soft, darkened edges fall outside it. */
  .blurred {
    --cover-blur: blur(18px) brightness(0.8);
    transform: scale(1.18);
  }
  .reveal {
    position: absolute;
    left: 50%;
    bottom: 8px;
    transform: translateX(-50%);
    padding: 3px 9px;
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    background: rgba(20, 26, 39, 0.85);
    color: var(--text-strong);
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
  }
  .nsfw,
  .warn {
    position: absolute;
    right: 8px;
    bottom: 8px;
    padding: 2px 7px;
    border-radius: 6px;
    background: rgba(20, 26, 39, 0.8);
    color: var(--muted);
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.06em;
  }
  .warn {
    color: #f3a874;
  }
  .problem {
    position: absolute;
    inset: auto 4px 4px 4px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    padding: 5px;
    border-radius: 6px;
    background: rgba(20, 26, 39, 0.88);
    color: #f3a874;
    font-size: 10px;
    text-align: center;
  }
  .retry {
    padding: 2px 8px;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-strong);
    font-size: 10px;
  }
</style>
