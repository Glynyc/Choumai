<script lang="ts">
  import { untrack } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorText } from "../lib/api";
  import { coverFor } from "../lib/covers";
  import { formatRating, languageName, platformName, shortList } from "../lib/format";
  import { imageSrc } from "../lib/media";
  import { library } from "../lib/stores/library.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import { sessions } from "../lib/stores/sessions.svelte";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { GameDetail, ListFields, WriteChange } from "../lib/types";
  import { writeback } from "../lib/stores/writeback.svelte";
  import CharactersTab from "./CharactersTab.svelte";
  import Cover from "./Cover.svelte";
  import EditGameDialog from "./EditGameDialog.svelte";
  import Icon from "./Icon.svelte";
  import InfoTab from "./InfoTab.svelte";
  import LabelsDropdown from "./LabelsDropdown.svelte";
  import LaunchPanel from "./LaunchPanel.svelte";
  import MatchDialog from "./MatchDialog.svelte";
  import ReleasesTab from "./ReleasesTab.svelte";
  import RoutesTab from "./RoutesTab.svelte";
  import { routeProgress } from "../lib/routes";

  let { gameId, onclose }: { gameId: number; onclose: () => void } = $props();

  let game = $state<GameDetail | null>(null);
  let loadError = $state("");
  let selectedId = $state<number | null>(null);
  let editing = $state(false);
  const reduceMotion = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  let matching = $state(false);
  /** "Show image" on a blurred cover, for this game only. */
  let revealCover = $state(false);
  let launchPanel: { launchInstall: (id: number) => void } | undefined = $state();
  type Tab = "info" | "releases" | "characters" | "routes";
  let tab = $state<Tab>("info");

  // Overlay is the portal root for floating menus and dialogs (see lib/portal.ts),
  // so the focus trap covers it rather than just the dialog.
  let overlay: HTMLDivElement | undefined = $state();
  let closeBtn: HTMLButtonElement | undefined = $state();

  // The backdrop is heavily blurred anyway, so it uses the real cover even when NSFW blur is on.
  const backdrop = $derived(imageSrc(game?.cover) ?? coverFor(game?.title ?? ""));
  const selected = $derived(game?.installs.find((i) => i.id === selectedId && !i.archived) ?? null);
  // Info bar: the selected install's own platform; with no installs, the owned releases' platforms,
  // else the platforms of all the VN's releases (VNDB), else "Unknown platform".
  // Language: the install's linked release; with no installs, the owned releases' languages;
  // else (or for an install without a release) the VN's original language.
  const platform = $derived.by(() => {
    if (selected) return { text: platformName(selected.platform), title: "" };
    const codes = game?.ownedPlatforms.length ? game.ownedPlatforms : (game?.vnPlatforms ?? []);
    return codes.length ? shortList(codes.map((p) => platformName(p))) : { text: platformName(null), title: "" };
  });
  const routes = $derived(game ? routeProgress(game.routesDone, game.routesTotal) : null);
  const language = $derived(
    selected
      ? languageName(selected.release?.languages[0] ?? game?.olang)
      : game?.ownedLanguages.length
        ? game.ownedLanguages.map((l) => languageName(l)).join(", ")
        : languageName(game?.olang),
  );

  /** Reloads the detail (and the library list, whose totals may have changed). */
  async function reload(opts: { select?: number } = {}) {
    try {
      const g = await api.getGame(gameId);
      game = g;
      const active = g.installs.filter((i) => !i.archived);
      if (opts.select != null) selectedId = opts.select;
      else if (selectedId == null || !active.some((i) => i.id === selectedId)) selectedId = g.selectedInstallId;
      loadError = "";
    } catch (e) {
      loadError = errorText(e);
    }
  }

  async function changed(opts: { select?: number } = {}) {
    await Promise.all([reload(opts), library.refresh()]);
  }

  $effect(() => {
    gameId;
    selectedId = null;
    game = null;
    revealCover = false;
    tab = initialTab();
    reload();
  });

  // A VNDB refresh finished, or a play session ended: show the new data.
  let seenVersion = vndb.version + sessions.version * 1_000_000;
  $effect(() => {
    const v = vndb.version + sessions.version * 1_000_000;
    if (v !== seenVersion) {
      seenVersion = v;
      reload();
    }
  });

  function initialTab(): Tab {
    // Dev only: `?mock&open=1&tab=releases`.
    const t = import.meta.env.DEV ? new URLSearchParams(location.search).get("tab") : null;
    if (t === "releases" || t === "characters" || t === "routes") return t;
    return untrack(() => library.openTab);
  }

  function refreshVndb() {
    if (game) vndb.refresh([game.id]);
  }

  function openVndb() {
    if (game?.vndbId) openUrl(`https://vndb.org/${game.vndbId}`).catch((e) => ui.toast(errorText(e), "error"));
  }

  $effect(() => {
    const prev = document.activeElement as HTMLElement | null;
    closeBtn?.focus();
    return () => prev?.focus();
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      onclose();
      return;
    }
    if (e.key !== "Tab" || !overlay) return;
    const focusable = [
      ...overlay.querySelectorAll<HTMLElement>(
        'button:not([disabled]), a[href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
      ),
    ];
    if (!focusable.length) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }

  // My score (1–10, one decimal, stored ×10 like VNDB) here; start/finish dates in the Info tab.
  async function saveList(patch: Partial<ListFields>, revert: () => void) {
    if (!game) return;
    try {
      const id = game.id;
      await api.setGameListFields(id, { vote: game.vote, started: game.started, finished: game.finished, ...patch });
      await changed();
      const changes: WriteChange[] = [];
      if ("vote" in patch) changes.push({ kind: "vote", gameId: id, vote: patch.vote ?? null });
      if ("started" in patch) changes.push({ kind: "started", gameId: id, date: patch.started ?? null });
      if ("finished" in patch) changes.push({ kind: "finished", gameId: id, date: patch.finished ?? null });
      writeback.offer(changes);
    } catch (e) {
      ui.toast(errorText(e), "error");
      revert();
    }
  }

  const scoreText = (v: number | null) => (v == null ? "" : String(v / 10));

  function saveScore(el: HTMLInputElement) {
    if (!game) return;
    const before = scoreText(game.vote);
    const raw = el.value.trim().replace(",", ".");
    let vote: number | null = null;
    if (raw) {
      const n = Number(raw);
      if (!Number.isFinite(n) || n < 1 || n > 10) {
        ui.toast("My score is from 1 to 10 (one decimal, like VNDB).", "error");
        el.value = before;
        return;
      }
      vote = Math.round(n * 10);
    }
    if (vote === game.vote) return;
    saveList({ vote }, () => (el.value = before));
  }

  async function onDeleted() {
    editing = false;
    onclose();
    await library.refresh();
    ui.toast("Game removed from your library.");
  }
</script>

<svelte:window {onkeydown} />

<div class="overlay" data-portal-root bind:this={overlay} transition:fade={{ duration: reduceMotion ? 0 : 160 }}>
  <div class="backdrop" style:background-image={`url("${backdrop}")`}></div>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onclick={onclose}></div>

  <div
    class="dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="game-title"
    transition:scale={{ start: 0.97, duration: reduceMotion ? 0 : 180 }}
  >
    <button class="close icon-btn" bind:this={closeBtn} onclick={onclose} aria-label="Close">
      <Icon name="close" size={20} />
    </button>

    {#if !game}
      <p class="loading">{loadError || "Loading…"}</p>
    {:else}
      <header class="head">
        <div class="thumb">
          <Cover
            title={game.title}
            image={game.cover}
            minAge={game.minAge}
            lazy={false}
            retry
            revealed={revealCover}
            onreveal={() => (revealCover = !revealCover)}
          />
        </div>
        <div class="head-text">
          <div class="title-row">
            <h1 id="game-title">{game.title}</h1>
            <button class="icon-btn" title="Edit game" onclick={() => (editing = true)}><Icon name="edit" /></button>
          </div>
          {#if game.originalTitle}<div class="orig">{game.originalTitle}</div>{/if}
          <div class="head-meta">
            {#if game.rating}
              <span class="rating" title="VNDB rating"><Icon name="star" size={15} /> {formatRating(game.rating)}</span>
            {/if}
            <label class="myscore" title="My score, 1–10 (the same value as my VNDB vote)">
              <span>My score</span>
              <input
                type="text"
                inputmode="decimal"
                value={scoreText(game.vote)}
                placeholder="–"
                aria-label="My score, 1 to 10"
                onchange={(e) => saveScore(e.currentTarget)}
                onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
              />
              <small>/ 10</small>
            </label>
            {#if game.vndbId}
              <button class="vndb" onclick={openVndb}>VNDB {game.vndbId} <Icon name="external" size={13} /></button>
              <button class="btn small" onclick={refreshVndb} disabled={vndb.running}>
                {vndb.running ? "Refreshing…" : "Refresh from VNDB"}
              </button>
            {:else}
              <span class="muted">Not matched on VNDB yet</span>
              <button class="btn small" onclick={() => (matching = true)}>Match to VNDB</button>
            {/if}
          </div>
        </div>
      </header>

      <div class="infobar">
        <div class="info" title={platform.title || undefined}><span>Platform</span>{platform.text}</div>
        <div class="info"><span>Language</span>{language}</div>
        <div class="info labels"><span>Labels</span><LabelsDropdown {game} onchanged={() => changed()} /></div>
        {#if routes}
          <button class="info routes" class:complete={routes.complete} onclick={() => (tab = "routes")} title="Open the route checklist">
            <span>Routes</span>{routes.text}
          </button>
        {/if}
      </div>

      <div class="body">
        <section class="panel left">
          <div class="tabs" role="tablist">
            {#each [["info", "Info"], ["releases", "Releases"], ["characters", "Characters"], ["routes", "Routes"]] as [id, label] (id)}
              <button role="tab" class="tab" class:active={tab === id} aria-selected={tab === id} onclick={() => (tab = id as Tab)}>
                {label}
              </button>
            {/each}
          </div>
          <div class="tab-body">
            {#if tab === "info"}
              <InfoTab {game} onmatch={() => (matching = true)} onsavelist={saveList} />
            {:else if tab === "releases"}
              <ReleasesTab
                {game}
                onchanged={changed}
                onmatch={() => (matching = true)}
                onlaunch={(id) => launchPanel?.launchInstall(id)}
              />
            {:else if tab === "characters"}
              <CharactersTab {game} onmatch={() => (matching = true)} />
            {:else}
              <RoutesTab {game} onchanged={() => changed()} onmatch={() => (matching = true)} />
            {/if}
          </div>
        </section>

        <aside class="panel right">
          <LaunchPanel bind:this={launchPanel} {game} bind:selectedId onchanged={changed} ongoreleases={() => (tab = "releases")} />
        </aside>
      </div>
    {/if}
  </div>

  {#if matching && game}
    <MatchDialog {game} onclose={() => (matching = false)} onmatched={() => changed()} />
  {/if}

  {#if editing && game}
    <EditGameDialog {game} onclose={() => (editing = false)} onsaved={() => changed()} ondeleted={onDeleted} />
  {/if}
</div>

<style>
  /* Opaque base: the library must never show through, whether or not a cover loads. */
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 100;
    background: var(--bg);
    display: grid;
    place-items: center;
    padding: 24px;
    overflow: hidden;
  }
  .backdrop {
    position: absolute;
    inset: -60px;
    background-size: cover;
    background-position: center;
    filter: blur(40px) brightness(0.4) saturate(1.2);
    transform: scale(1.05);
  }
  .scrim {
    position: absolute;
    inset: 0;
    background: radial-gradient(ellipse at center, rgba(20, 26, 39, 0.2), rgba(20, 26, 39, 0.75));
  }
  /* Fixed height: switching tabs never moves or resizes the right panel.
     About 90% of the window, at least 760×560 (or the whole window when it's smaller),
     and at most 1600px wide so text lines stay readable. */
  .dialog {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(100%, max(760px, 90vw), 1600px);
    height: min(100%, max(560px, 90vh));
    overflow: hidden;
    padding: 28px;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-strong);
    background: rgba(27, 35, 51, 0.35);
    box-shadow: 0 30px 80px rgba(0, 0, 0, 0.5);
  }
  .loading {
    margin: 60px 0;
    text-align: center;
    color: var(--muted);
  }
  .close {
    position: absolute;
    top: 16px;
    right: 16px;
    color: var(--text);
  }
  .head {
    display: flex;
    gap: 22px;
    align-items: flex-end;
    padding-right: 40px;
  }
  .thumb {
    position: relative;
    flex: none;
    width: 110px;
    height: 165px;
    overflow: hidden;
    border-radius: 10px;
    border: 1px solid var(--border-strong);
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.45);
  }
  .head-text {
    flex: 1;
    min-width: 0;
  }
  .title-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  h1 {
    margin: 0;
    color: var(--text-strong);
    font-size: 32px;
    line-height: 1.15;
    font-weight: 800;
  }
  .orig {
    margin-top: 4px;
    color: var(--muted);
    font-size: 15px;
  }
  .head-meta {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-top: 12px;
  }
  .rating {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: #f3cf74;
    font-weight: 700;
  }
  .myscore {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
    font-size: 12px;
  }
  .myscore input {
    width: 44px;
    padding: 3px 6px;
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    background: rgba(0, 0, 0, 0.2);
    color: var(--text-strong);
    font-weight: 700;
    text-align: center;
  }
  .myscore input:focus {
    outline: none;
    border-color: var(--accent);
  }
  .vndb {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: 13px;
  }
  .vndb:hover {
    text-decoration: underline;
  }
  .infobar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 28px;
    margin: 22px 0 18px;
    padding: 12px 18px;
    border-radius: 12px;
    border: 1px solid var(--border);
    background: var(--glass);
    backdrop-filter: blur(20px);
  }
  .info {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--text-strong);
  }
  .info > span {
    color: var(--muted);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  button.info.routes {
    padding: 3px 10px 3px 0;
    border: none;
    border-radius: 6px;
    background: none;
    font-weight: 600;
  }
  button.info.routes:hover {
    color: var(--accent-strong);
  }
  button.info.routes.complete {
    color: #9fe0b8;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1.6fr) minmax(320px, 1fr);
    gap: 18px;
  }
  .panel.left {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 0;
  }
  /* One flex column: LaunchPanel keeps the selector, LAUNCH and stats fixed, and the area
     below them is the only scroll area. The panel itself never scrolls. */
  .panel.right {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 0;
    overflow: hidden;
  }
  .tabs {
    display: flex;
    gap: 4px;
    padding: 10px 14px 0;
    border-bottom: 1px solid var(--border);
  }
  .tab {
    padding: 8px 14px 10px;
    border: none;
    border-bottom: 2px solid transparent;
    background: none;
    color: var(--muted);
    font-weight: 600;
  }
  .tab:hover {
    color: var(--text);
  }
  .tab.active {
    color: var(--text-strong);
    border-bottom-color: var(--accent-strong);
  }
  .tab-body {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow-x: hidden;
    overflow-y: auto;
    padding: 20px 22px;
  }
  .panel {
    padding: 22px;
    border-radius: 14px;
    border: 1px solid var(--border);
    background: var(--glass);
    backdrop-filter: blur(20px);
  }
  .muted {
    color: var(--muted);
  }
  /* Short windows: a compact header leaves more room for the panels. */
  @media (max-height: 780px) {
    .dialog {
      padding: 18px 22px;
    }
    .thumb {
      width: 64px;
      height: 96px;
    }
    h1 {
      font-size: 24px;
    }
    .head-meta {
      margin-top: 8px;
    }
    .infobar {
      margin: 12px 0 12px;
      padding: 8px 14px;
    }
  }
  @media (max-width: 820px) {
    .dialog {
      overflow-y: auto;
    }
    .body {
      flex: none;
      grid-template-columns: 1fr;
    }
    .panel.left {
      height: 70vh;
    }
    /* One column: the dialog scrolls, so the runner area just takes its content's height. */
    .panel.right :global(.scroll) {
      flex: none;
      overflow: visible;
    }
  }
</style>
