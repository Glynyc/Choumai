<!-- Friends (Phase 9): VNDB users whose public lists are cached here. Their lists are read
     without any token, kept on this PC only, and never written to. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorText } from "../lib/api";
  import { formatRelative } from "../lib/format";
  import { library } from "../lib/stores/library.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { FriendInfo, StatsData } from "../lib/types";
  import AddFromVndbDialog from "./AddFromVndbDialog.svelte";
  import FriendCompare from "./FriendCompare.svelte";
  import FriendGamesDialog from "./FriendGamesDialog.svelte";
  import Icon from "./Icon.svelte";
  import StatsPage from "./StatsPage.svelte";

  let friends = $state<FriendInfo[]>([]);
  let loaded = $state(false);
  let selectedId = $state<number | null>(null);
  const selected = $derived(friends.find((f) => f.id === selectedId) ?? null);
  // Dev only: `?mock&friends&compare` opens the Compare tab.
  let tab = $state<"stats" | "compare">(import.meta.env.DEV && new URLSearchParams(location.search).has("compare") ? "compare" : "stats");

  let input = $state("");
  let adding = $state(false);
  let refreshing = $state(false);

  let theirs = $state<StatsData | null>(null);
  let mine = $state<StatsData | null>(null);
  /** My library by VNDB ID, for "In my library" and opening my games. */
  const myGames = $derived(new Map((mine?.games ?? []).filter((g) => g.vndbId).map((g) => [g.vndbId!, g.id])));

  let listing = $state<{ title: string; ids: number[] } | null>(null);
  let addVn = $state<string | null>(null);

  onMount(loadFriends);

  async function loadFriends(select?: number) {
    try {
      friends = await api.friendsList();
      loaded = true;
      if (select != null) selectedId = select;
      if (selectedId == null || !friends.some((f) => f.id === selectedId)) selectedId = friends[0]?.id ?? null;
    } catch (e) {
      ui.toast(`Couldn't load your friends: ${errorText(e)}`, "error");
    }
  }

  async function loadTheirs(id: number) {
    try {
      const d = await api.friendStatsData(id);
      if (id === selectedId) theirs = d;
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  // Their data when the selection changes; mine when my library may have changed.
  $effect(() => {
    const id = selectedId;
    theirs = null;
    if (id != null) loadTheirs(id);
  });
  $effect(() => {
    vndb.version;
    api.statsData().then((d) => (mine = d)).catch(() => {});
  });

  async function add(e: SubmitEvent) {
    e.preventDefault();
    if (!input.trim() || adding) return;
    adding = true;
    try {
      const r = await api.friendAdd(input.trim());
      input = "";
      await loadFriends(r.friend.id);
      if (r.error) ui.toast(`Added ${r.friend.username}, but their list couldn't be fetched: ${r.error}`, "error");
      else ui.toast(`Added ${r.friend.username}: ${r.friend.entries} public entries.`);
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      adding = false;
    }
  }

  async function refresh() {
    if (!selected || refreshing) return;
    refreshing = true;
    const id = selected.id;
    try {
      const r = await api.friendRefresh(id);
      await loadFriends();
      await loadTheirs(id);
      if (r.error) ui.toast(`Couldn't refresh ${r.friend.username}: ${r.error}. Showing the saved list.`, "error");
      else ui.toast(`${r.friend.username}'s list is up to date.`);
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      refreshing = false;
    }
  }

  async function remove() {
    if (!selected) return;
    const f = selected;
    const ok = await ui.confirm({
      title: `Remove ${f.username}?`,
      message: `Their saved list is deleted from this PC. Nothing changes on VNDB, and you can add them again any time.`,
      confirmLabel: "Remove",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.friendRemove(f.id);
      selectedId = null;
      await loadFriends();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  function openProfile() {
    if (selected) openUrl(`https://vndb.org/${selected.userId}`).catch((e) => ui.toast(errorText(e), "error"));
  }

  const listedGames = $derived(listing && theirs ? theirs.games.filter((g) => listing!.ids.includes(g.id)) : []);
</script>

<div class="page">
  <h1>Friends</h1>
  <p class="intro">
    Compare your list with other VNDB users. Only their <strong>public</strong> list is read, without your token; it's saved on
    this PC only, and nothing is ever written to their list.
  </p>

  <div class="layout">
    <aside class="side">
      <form class="add" onsubmit={add}>
        <input class="input" bind:value={input} placeholder="VNDB username or u123" aria-label="VNDB username, user ID or profile link" disabled={adding} />
        <button class="btn primary" type="submit" disabled={!input.trim() || adding}>{adding ? "Adding…" : "Add"}</button>
      </form>
      {#if loaded && !friends.length}
        <p class="hint">No friends yet. Add someone by their VNDB username, user ID (u123) or profile link.</p>
      {/if}
      <ul class="friends">
        {#each friends as f (f.id)}
          <li>
            <button class="friend" class:on={f.id === selectedId} onclick={() => (selectedId = f.id)}>
              <span class="fname">{f.username}</span>
              <span class="fsub">
                {f.entries} VNs · {f.fetchedAt ? `updated ${formatRelative(f.fetchedAt)}` : "never fetched"}
                {#if f.isMe}<span class="warn"> · your own account</span>{:else if f.fetchError}<span class="warn" title={f.fetchError}> · last refresh failed</span>{/if}
              </span>
            </button>
          </li>
        {/each}
      </ul>
    </aside>

    <section class="main">
      {#if selected}
        <div class="fhead">
          <div>
            <h2>{selected.username}</h2>
            <p class="hint">
              <button class="link" onclick={openProfile}>vndb.org/{selected.userId} <Icon name="external" size={12} /></button>
              · {selected.entries} public VNs, {selected.scored} scored{selected.releases ? `, ${selected.releases} releases` : ""}
              · {selected.fetchedAt ? `fetched ${formatRelative(selected.fetchedAt)}` : "not fetched yet"}
            </p>
          </div>
          <div class="actions">
            {#if !selected.isMe}
              <button class="btn small" onclick={refresh} disabled={refreshing}>{refreshing ? "Refreshing…" : "Refresh"}</button>
            {/if}
            <button class="btn small danger-ghost" onclick={remove}>Remove</button>
          </div>
        </div>
        {#if selected.isMe}
          <p class="error-box">
            This is your own VNDB account ({selected.username}, {selected.userId}), added before Choumai refused that. Comparing you
            with yourself always gives 100%, so there's nothing to show; your own list is under <strong>My Stats</strong>. Use
            Remove to take it off this list.
          </p>
        {:else if selected.fetchError}
          <p class="error-box">The last refresh failed: {selected.fetchError}. Showing the list saved {selected.fetchedAt ? formatRelative(selected.fetchedAt) : "earlier"}.</p>
        {/if}

        {#if !selected.isMe}
          <div class="tabs" role="tablist">
            <button role="tab" class="tab" class:active={tab === "stats"} aria-selected={tab === "stats"} onclick={() => (tab = "stats")}>Their stats</button>
            <button role="tab" class="tab" class:active={tab === "compare"} aria-selected={tab === "compare"} onclick={() => (tab = "compare")}>Compare</button>
          </div>
        {/if}

        {#if selected.isMe}
          <!-- No stats or comparison for my own account. -->
        {:else if !theirs}
          <p class="hint">Loading…</p>
        {:else if tab === "stats"}
          <p class="hint note">Playtime only exists for games played through Choumai, so it isn't shown for friends.</p>
          <StatsPage friend={{ name: selected.username, data: theirs }} onshowgames={(title, ids) => (listing = { title, ids })} />
        {:else if mine}
          <FriendCompare me={mine} them={theirs} name={selected.username} onopen={(id) => library.open(id)} onadd={(vn) => (addVn = vn)} />
        {/if}
      {:else if loaded && friends.length}
        <p class="hint">Pick a friend.</p>
      {/if}
    </section>
  </div>
</div>

{#if listing && selected}
  <FriendGamesDialog
    title={listing.title}
    games={listedGames}
    {myGames}
    name={selected.username}
    onclose={() => (listing = null)}
    onopen={(id) => ((listing = null), library.open(id))}
    onadd={(vn) => ((listing = null), (addVn = vn))}
  />
{/if}

{#if addVn}
  <AddFromVndbDialog initial={addVn} onclose={() => (addVn = null)} />
{/if}

<style>
  .page {
    max-width: 1440px;
    margin: 0 auto;
    padding: 28px 28px 60px;
  }
  h1 {
    margin: 0 0 6px;
    color: var(--text-strong);
  }
  .intro {
    margin: 0 0 20px;
    color: var(--muted);
  }
  .layout {
    display: grid;
    grid-template-columns: 260px minmax(0, 1fr);
    gap: 24px;
    align-items: start;
  }
  @media (max-width: 900px) {
    .layout {
      grid-template-columns: 1fr;
    }
  }
  .side {
    position: sticky;
    top: 0;
  }
  .add {
    display: flex;
    gap: 8px;
    margin-bottom: 14px;
  }
  .add .input {
    flex: 1;
    min-width: 0;
  }
  .friends {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .friend {
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 100%;
    padding: 8px 12px;
    border-radius: 8px;
    border: 1px solid transparent;
    background: none;
    text-align: left;
  }
  .friend:hover {
    background: rgba(255, 255, 255, 0.04);
  }
  .friend.on {
    border-color: var(--border-strong);
    background: var(--surface);
  }
  .fname {
    color: var(--text-strong);
    font-weight: 600;
  }
  .fsub {
    color: var(--muted);
    font-size: 12px;
  }
  .warn {
    color: #ff9e9a;
  }
  .main {
    min-width: 0;
  }
  .fhead {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
  }
  h2 {
    margin: 0;
    color: var(--text-strong);
    font-size: 22px;
  }
  .actions {
    display: flex;
    gap: 8px;
    flex: none;
  }
  .hint {
    margin: 4px 0 0;
    color: var(--muted);
    font-size: 12px;
  }
  .note {
    margin: 0 0 4px;
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: 12px;
  }
  .link:hover {
    text-decoration: underline;
  }
  .error-box {
    margin: 12px 0 0;
  }
  .tabs {
    display: flex;
    gap: 4px;
    margin: 16px 0 14px;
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
  /* The embedded stats page fills the column. */
  .main :global(.page) {
    max-width: none;
    padding: 0;
  }
</style>
