<script lang="ts">
  import logo from "../assets/logo.svg";
  import { api, errorText, pickExecutable } from "../lib/api";
  import { portal } from "../lib/portal";
  import { library } from "../lib/stores/library.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import Icon from "./Icon.svelte";
  import AddFromVndbDialog from "./AddFromVndbDialog.svelte";
  import ScanDialog from "./ScanDialog.svelte";
  import SteamDialog from "./SteamDialog.svelte";

  let menuOpen = $state(false);
  let addBtn: HTMLButtonElement | undefined = $state();
  let menu: HTMLDivElement | undefined = $state();
  let scanning = $state(false);
  // Dev: `/?mock&steamfind` opens "Find Steam games…".
  let findingSteam = $state(import.meta.env.DEV && new URLSearchParams(location.search).has("steamfind"));
  // Dev only: `?mock&addvndb` opens the dialog, for screenshots.
  const devAdd = import.meta.env.DEV ? new URLSearchParams(location.search).get("addvndb") : null;
  let addingVndb = $state(devAdd !== null);

  function onWindowClick(e: MouseEvent) {
    const t = e.target as Node;
    if (menuOpen && !addBtn?.contains(t) && !menu?.contains(t)) menuOpen = false;
  }

  async function addFromExe() {
    menuOpen = false;
    const path = await pickExecutable();
    if (!path) return;
    try {
      const id = await api.addGameFromExe(path);
      ui.page = "library";
      await library.refresh();
      library.open(id);
    } catch (e) {
      ui.toast(`Couldn't add the game: ${errorText(e)}`, "error");
    }
  }

  function scan() {
    menuOpen = false;
    scanning = true;
  }
</script>

<svelte:window onclick={onWindowClick} />

<header class="topbar">
  <div class="brand">
    <img src={logo} alt="" width="30" height="30" />
    <span class="wordmark">Choumai</span>
  </div>

  <nav>
    <button class="tab" class:active={ui.page === "library"} onclick={() => (ui.page = "library")}>My Library</button>
    <button class="tab" class:active={ui.page === "stats"} onclick={() => (ui.page = "stats")}>My Stats</button>
    <button class="tab" class:active={ui.page === "friends"} onclick={() => (ui.page = "friends")}>Friends</button>
  </nav>

  <div class="actions">
    <button class="icon-btn" title="Add games" aria-expanded={menuOpen} bind:this={addBtn} onclick={() => (menuOpen = !menuOpen)}>
      <Icon name="plus" />
    </button>
    <button
      class="icon-btn"
      class:on={ui.page === "settings"}
      title="Settings"
      onclick={() => (ui.page = ui.page === "settings" ? "library" : "settings")}
    >
      <Icon name="settings" />
    </button>
  </div>
</header>

{#if menuOpen}
  <div class="menu" bind:this={menu} use:portal={{ anchor: addBtn, align: "end" }}>
    <button onclick={addFromExe}><Icon name="plus" size={16} /> Add a game from its executable…</button>
    <button onclick={scan}><Icon name="folder" size={16} /> Scan a folder for games…</button>
    <button onclick={() => ((menuOpen = false), (addingVndb = true))}><Icon name="search" size={16} /> Add from VNDB…</button>
    <button onclick={() => ((menuOpen = false), (findingSteam = true))}><Icon name="play" size={16} /> Find Steam games…</button>
  </div>
{/if}

{#if addingVndb}
  <AddFromVndbDialog initial={devAdd ?? ""} onclose={() => (addingVndb = false)} />
{/if}

{#if scanning}
  <ScanDialog onclose={() => (scanning = false)} />
{/if}

{#if findingSteam}
  <SteamDialog onclose={() => (findingSteam = false)} />
{/if}

<style>
  .topbar {
    display: flex;
    align-items: center;
    gap: 32px;
    height: 60px;
    padding: 0 28px;
    background: var(--bg-deep);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .wordmark {
    font-size: 19px;
    font-weight: 700;
    letter-spacing: 0.04em;
    color: var(--text-strong);
  }
  nav {
    display: flex;
    gap: 20px;
    height: 100%;
  }
  .tab {
    height: 100%;
    padding: 0 6px;
    background: none;
    border: none;
    border-bottom: 2px solid transparent;
    color: var(--muted);
    font-weight: 600;
    letter-spacing: 0.02em;
  }
  .tab.active {
    color: var(--text-strong);
    border-bottom-color: var(--accent-strong);
  }
  .actions {
    margin-left: auto;
    display: flex;
    gap: 4px;
  }
  .icon-btn.on {
    color: var(--text-strong);
    background: rgba(255, 255, 255, 0.08);
  }
  .menu {
    min-width: 260px;
    padding: 6px;
    border-radius: var(--radius);
    border: 1px solid var(--border-strong);
    background: var(--surface);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
  }
  .menu button {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 9px 10px;
    border: none;
    border-radius: 6px;
    background: none;
    text-align: left;
  }
  .menu button:hover {
    background: rgba(255, 255, 255, 0.07);
  }
</style>
