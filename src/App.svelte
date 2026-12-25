<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import ContinuePlaying from "./components/ContinuePlaying.svelte";
  import CoverGrid from "./components/CoverGrid.svelte";
  import GameModal from "./components/GameModal.svelte";
  import ListView from "./components/ListView.svelte";
  import SettingsPage from "./components/SettingsPage.svelte";
  import StatsPage from "./components/StatsPage.svelte";
  import FriendsPage from "./components/FriendsPage.svelte";
  import ImportLibraryDialog from "./components/ImportLibraryDialog.svelte";
  import { api } from "./lib/api";
  import type { LibraryImportSource } from "./lib/types";
  import ConfirmHost from "./components/ConfirmHost.svelte";
  import WriteConfirmHost from "./components/WriteConfirmHost.svelte";
  import RefreshProgress from "./components/RefreshProgress.svelte";
  import ReplacingOverlay from "./components/ReplacingOverlay.svelte";
  import Toasts from "./components/Toasts.svelte";
  import Toolbar from "./components/Toolbar.svelte";
  import TopBar from "./components/TopBar.svelte";
  import { library } from "./lib/stores/library.svelte";
  import { ui } from "./lib/stores/ui.svelte";
  import { sessions } from "./lib/stores/sessions.svelte";
  import { vndb } from "./lib/stores/vndb.svelte";

  let ready = $state(false);
  /** First start of a release build with an empty library: offer the dev build's library. */
  let importOffer = $state<LibraryImportSource | null>(null);

  onMount(async () => {
    // The tray's Continue playing (0.3.0): a game without an install opens here; launch errors toast.
    listen<number>("tray-open-game", (e) => library.open(e.payload)).catch(() => {});
    listen<string>("tray-toast", (e) => ui.toast(e.payload, "error")).catch(() => {});
    await Promise.all([library.loadPrefs(), vndb.init(), sessions.init()]);
    ready = true;
    api.importOffer().then((o) => (importOffer = o)).catch(() => {});
    // Dev only (mock backend): `?mock&open=<gameId>` opens a game, for screenshots and layout checks.
    const open = import.meta.env.DEV ? new URLSearchParams(location.search).get("open") : null;
    if (open) library.open(Number(open));
    if (import.meta.env.DEV && new URLSearchParams(location.search).has("settings")) ui.page = "settings";
    if (import.meta.env.DEV && new URLSearchParams(location.search).has("stats")) ui.page = "stats";
    if (import.meta.env.DEV && new URLSearchParams(location.search).has("friends")) ui.page = "friends";
    // Dev only: `?mock&settings&replacing` (or `=restore`) shows the overlay of an import/restore.
    const replacing = import.meta.env.DEV ? new URLSearchParams(location.search).get("replacing") : null;
    if (replacing !== null) ui.replacing = replacing === "restore" ? "restore" : "import";
  });

  // A VNDB refresh finished: covers, titles and dates in the library may have changed.
  let seenVersion = 0;
  $effect(() => {
    if (vndb.version !== seenVersion) {
      seenVersion = vndb.version;
      library.refresh();
    }
  });

  // Links in VNDB descriptions (marked data-ext by the BBCode converter) open in the system browser,
  // never inside the app's webview.
  function onclick(e: MouseEvent) {
    const a = (e.target as Element | null)?.closest?.("a[href]") as HTMLAnchorElement | null;
    if (!a) return;
    e.preventDefault();
    if (a.hasAttribute("data-ext") && /^https?:\/\//i.test(a.href)) openUrl(a.href).catch(() => {});
  }

  // Re-query whenever search, sort or filters change (search is debounced).
  let lastSearch = "";
  $effect(() => {
    const q = library.query;
    if (!ready) return;
    const typing = q.search !== lastSearch;
    lastSearch = q.search;
    const t = setTimeout(() => library.refresh(), typing ? 150 : 0);
    return () => clearTimeout(t);
  });
</script>

<div class="app" inert={library.selectedId !== null}>
  <TopBar />
  <main>
    {#if ui.page === "settings"}
      <SettingsPage />
    {:else if ui.page === "stats"}
      <StatsPage />
    {:else if ui.page === "friends"}
      <FriendsPage />
    {:else}
      <Toolbar />
      <div class="content">
        {#if !library.loaded}
          <div class="empty">Loading your library…</div>
        {:else if library.games.length === 0 && library.totalCount === 0}
          <div class="empty">
            <h2>Your library is empty</h2>
            <p>Use <strong>+</strong> in the top bar to add a game from its executable, scan a folder of games, or add VNs from VNDB.</p>
          </div>
        {:else}
          <!-- Continue playing: hidden while searching or filtering, and until something has been played. -->
          {#if library.recent.length > 0 && !library.hasFilters}
            <ContinuePlaying />
          {/if}
          {#if library.games.length === 0}
            <div class="empty">No games match your search or filters.</div>
          {:else if library.view === "grid"}
            <CoverGrid />
          {:else}
            <ListView />
          {/if}
        {/if}
      </div>
    {/if}
  </main>
</div>

{#if library.selectedId !== null}
  <GameModal gameId={library.selectedId} onclose={() => library.close()} />
{/if}

<svelte:document {onclick} />

{#if importOffer}
  <ImportLibraryDialog initial={importOffer} firstStart onclose={() => (importOffer = null)} />
{/if}

<ConfirmHost />
<WriteConfirmHost />
<RefreshProgress />
<ReplacingOverlay />
<Toasts />

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  main {
    flex: 1;
    overflow-y: auto;
  }
  .content {
    padding: 4px 28px 40px;
  }
  .empty {
    padding: 80px 0;
    text-align: center;
    color: var(--muted);
  }
  .empty h2 {
    margin: 0 0 8px;
    color: var(--text-strong);
    font-size: 20px;
  }
</style>
