<script lang="ts">
  import { api, errorText } from "../lib/api";
  import { formatPlaytime, formatRelative } from "../lib/format";
  import { installLabel } from "../lib/releases";
  import { STEAM_STOP_HINT } from "../lib/steam";
  import { sessions } from "../lib/stores/sessions.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { GameDetail } from "../lib/types";
  import Icon from "./Icon.svelte";
  import InstallBreakdown from "./InstallBreakdown.svelte";
  import InstallDialog from "./InstallDialog.svelte";
  import InstallSelector from "./InstallSelector.svelte";
  import RunnerSettings from "./RunnerSettings.svelte";
  import SessionsDialog from "./SessionsDialog.svelte";

  let {
    game,
    selectedId = $bindable(),
    onchanged,
    ongoreleases,
  }: {
    game: GameDetail;
    selectedId: number | null;
    onchanged: (opts?: { select?: number }) => Promise<void>;
    /** Install management lives in the Releases tab. */
    ongoreleases: () => void;
  } = $props();

  const active = $derived(game.installs.filter((i) => !i.archived));
  const selected = $derived(active.find((i) => i.id === selectedId) ?? null);
  let editingId = $state<number | null>(null);
  const editing = $derived(game.installs.find((i) => i.id === editingId) ?? null);

  const running = $derived(sessions.forGame(game.id));
  const runningInstall = $derived(running ? game.installs.find((i) => i.id === running.installId) : null);
  const failure = $derived(sessions.failures[game.id] ?? null);
  let starting = $state(false);

  // The selector, LAUNCH and stats never scroll; the area below them is the panel's only
  // scroll area. When it's too short to be useful, the runner settings start as a closed
  // expander instead.
  const COMPACT_BELOW = 170;
  let scrollHeight = $state(0);
  const compact = $derived(scrollHeight > 0 && scrollHeight < COMPACT_BELOW);
  let runnerOpen = $state(false);
  /** The Sessions dialog: closed, open, or open straight on "Add session". */
  // Dev: `&sessions` opens the dialog, `&sessions=add` on "Add session".
  const devSessions = import.meta.env.DEV ? new URLSearchParams(location.search).get("sessions") : null;
  let sessionsOpen = $state<false | "list" | "add">(devSessions === null ? false : devSessions === "add" ? "add" : "list");

  async function launch(id = selected?.id) {
    if (id == null) return;
    starting = true;
    try {
      await sessions.launch(game.id, id);
    } finally {
      starting = false;
    }
  }

  /** "Launch this release" in the Releases tab: select an install and launch it. */
  export function launchInstall(id: number) {
    select(id);
    launch(id);
  }

  async function select(id: number) {
    selectedId = id;
    try {
      await api.pickInstall(game.id, id);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }
</script>

<div class="launch">
  <div class="fixed">
  {#if active.length === 0}
    <div class="not-installed">
      <strong>Not installed</strong>
      <p class="note">Set an install location for one of its releases.</p>
      <button class="btn" onclick={ongoreleases}>Go to Releases</button>
    </div>
  {:else}
    {#if active.length > 1}
      <InstallSelector
        installs={active}
        {selectedId}
        defaultId={game.defaultInstallId}
        onselect={select}
        onedit={(id) => (editingId = id)}
        onsetdefault={async (id) => {
          try {
            await api.setDefaultInstall(game.id, id);
            await onchanged();
          } catch (e) {
            ui.toast(errorText(e), "error");
          }
        }}
      />
    {/if}
    {#if running}
      <div class="running-row">
        <div class="launch-btn running" class:waiting={running.waiting} role="status">
          {#if running.waiting}
            <span class="pulse"></span> Starting…
          {:else}
            <span class="pulse"></span> Running · {formatPlaytime(sessions.elapsed(running))}
          {/if}
        </div>
        {#if sessions.waitingToClose(running)}
          <button class="btn danger stop" onclick={() => sessions.forceStop(running.sessionId)} title="End the game now (unsaved progress is lost)">
            Force close
          </button>
        {:else}
          <button
            class="btn danger-ghost stop"
            onclick={() => sessions.stop(running.sessionId)}
            disabled={sessions.isStopping(running)}
            title={running.steam && !running.waiting ? STEAM_STOP_HINT : running.steam ? "Stop waiting for Steam" : "Ask the game to quit"}>{sessions.isStopping(running) ? "Closing…" : "Stop"}</button
          >
        {/if}
      </div>
      {#if sessions.waitingToClose(running)}
        <p class="note" role="status">Waiting for the game to close… If it asks whether to quit, answer it in the game's window.</p>
      {/if}
      {#if running.steam && running.waiting}
        <p class="note">
          Waiting for Steam. If this takes long, check its window: it may be updating or asking something.
        </p>
      {:else if running.steam}
        <p class="note">{active.length > 1 && runningInstall ? `Playing ${installLabel(runningInstall)}. ` : ""}{STEAM_STOP_HINT}</p>
      {:else if running.waiting && runningInstall?.runner !== "native"}
        <p class="note">
          {runningInstall?.runner === "umu" ? "Proton" : "Wine"} is getting ready. The first start can take a few minutes{runningInstall?.runner === "umu" ? " (umu downloads Proton)" : ""}.
          Playtime starts when the game appears.
        </p>
      {:else if runningInstall && active.length > 1}<p class="note">Playing {installLabel(runningInstall)}</p>{/if}
    {:else}
      <button class="launch-btn" onclick={() => launch()} disabled={starting || !selected}>
        <Icon name="play" size={20} /> {starting ? "STARTING…" : "LAUNCH"}
      </button>
      {#if selected?.exeMissing}
        <p class="note missing">
          Missing: the launcher isn't on this computer.
          <button class="linkish" onclick={() => (editingId = selected?.id ?? null)}>Edit install</button> or use Settings → Fix install
          paths.
        </p>
      {/if}
    {/if}
    {#if failure && !running}
      <div class="failure" role="alert">
        <strong>Couldn't play</strong>
        <pre>{failure}</pre>
      </div>
    {/if}
  {/if}

  <dl class="stats">
    <div>
      <dt>Total playtime</dt>
      <dd>{formatPlaytime(game.playtimeS)}</dd>
    </div>
    <div>
      <dt>Last played</dt>
      <dd>{formatRelative(game.lastPlayed)}</dd>
    </div>
    <div>
      <dt>Play count</dt>
      <dd>{game.playCount}</dd>
    </div>
  </dl>
  </div>

  <!-- The panel's only scroll area: it takes the height left below the stats. -->
  <div class="scroll" bind:clientHeight={scrollHeight} data-compact={compact}>
    <div class="session-links">
      <button class="linkish" onclick={() => (sessionsOpen = "list")}>Sessions</button>
      <span aria-hidden="true">·</span>
      <button class="linkish" onclick={() => (sessionsOpen = "add")}>Add playtime</button>
    </div>
    {#if game.installs.length > 1 || (game.installs.length > 0 && game.unassignedPlayCount > 0)}
      <InstallBreakdown
        installs={game.installs}
        defaultId={game.defaultInstallId}
        unassigned={{ playtimeS: game.unassignedPlaytimeS, playCount: game.unassignedPlayCount }}
      />
    {/if}

    {#if selected}
      {#if compact}
        <button class="expander" aria-expanded={runnerOpen} onclick={() => (runnerOpen = !runnerOpen)}>
          Runner settings <span class="chev" class:up={runnerOpen}><Icon name="chevron" size={14} /></span>
        </button>
      {/if}
      {#if !compact || runnerOpen}
        {#if selected.steamAppId != null}
          <!-- Steam starts the game with its own Proton, prefix and launch options. -->
          <p class="note steam">
            Launches through Steam (app {selected.steamAppId}). Proton, the prefix and launch options are set in Steam, not here.
          </p>
        {:else}
          {#key selected.id}
            <RunnerSettings install={selected} onchanged={() => onchanged()} />
          {/key}
        {/if}
      {/if}
    {/if}
  </div>
</div>

{#if sessionsOpen}
  <SessionsDialog {game} startAdding={sessionsOpen === "add"} onclose={() => (sessionsOpen = false)} onchanged={() => onchanged()} />
{/if}

{#if editing}
  <InstallDialog
    install={editing}
    onclose={() => (editingId = null)}
    onsaved={() => onchanged()}
    onarchived={async () => {
      const name = editing?.name;
      editingId = null;
      await onchanged();
      ui.toast(`Archived "${name}". Its playtime still counts towards the total.`);
    }}
  />
{/if}

<style>
  .launch {
    display: flex;
    flex: 1;
    min-height: 0;
    flex-direction: column;
  }
  .fixed {
    flex: none;
    padding: 22px 22px 4px;
  }
  /* Never a second scroll area: the panel itself doesn't scroll (GameModal). */
  /* position: relative contains absolutely positioned descendants, so the scroll area
     clips them; otherwise they overflow the panel and focusing one scrolls the panel. */
  .scroll {
    position: relative;
    flex: 1 1 0;
    min-height: 0;
    overflow-y: auto;
    /* Bottom spacing as the last child's margin: padding couldn't shrink and would push
       the area past the panel when the fixed part nearly fills it. */
    padding: 0 22px;
  }
  .scroll > :global(:last-child) {
    margin-bottom: 22px;
  }
  .expander {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    margin-top: 14px;
    padding: 9px 12px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-strong);
    font-size: 13px;
    font-weight: 600;
  }
  .expander:hover {
    background: rgba(255, 255, 255, 0.07);
  }
  .chev {
    display: inline-grid;
    transition: transform 0.15s;
  }
  .chev.up {
    transform: rotate(180deg);
  }
  .launch-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    width: 100%;
    height: 56px;
    border: none;
    border-radius: 12px;
    background: linear-gradient(180deg, #7fa0cf, #5b7aa6);
    color: #fff;
    font-size: 17px;
    font-weight: 800;
    letter-spacing: 0.14em;
    box-shadow:
      0 8px 24px rgba(91, 122, 166, 0.45),
      inset 0 1px 0 rgba(255, 255, 255, 0.25);
    transition:
      transform 0.15s,
      box-shadow 0.15s,
      filter 0.15s;
  }
  .launch-btn:hover:not(:disabled) {
    transform: translateY(-1px);
    filter: brightness(1.08);
    box-shadow:
      0 12px 30px rgba(91, 122, 166, 0.6),
      inset 0 1px 0 rgba(255, 255, 255, 0.25);
  }
  .running-row {
    display: flex;
    gap: 8px;
  }
  .running-row .launch-btn {
    flex: 1;
    font-size: 16px;
  }
  .stop {
    flex: none;
  }
  .failure {
    margin-top: 12px;
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px solid rgba(243, 140, 116, 0.4);
    background: rgba(243, 140, 116, 0.08);
    color: #f3b4a4;
    font-size: 12px;
  }
  .failure pre {
    margin: 4px 0 0;
    max-height: 140px;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-family: inherit;
  }
  .launch-btn.running {
    background: linear-gradient(180deg, #4f8f74, #3c7059);
    cursor: default;
    letter-spacing: 0.06em;
  }
  .launch-btn.running.waiting {
    background: linear-gradient(180deg, #5d6f8f, #47566f);
  }
  .pulse {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: #b6f0d2;
    animation: pulse 1.2s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.3;
      transform: scale(0.7);
    }
  }
  .note {
    margin: 8px 0 0;
    color: var(--muted);
    font-size: 12px;
    text-align: center;
  }
  .note.missing {
    color: #f3b574;
  }
  .session-links {
    display: flex;
    justify-content: center;
    gap: 8px;
    margin-top: 10px;
    color: var(--muted);
    font-size: 12px;
  }
  .linkish {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: inherit;
    text-decoration: underline;
  }
  .stats {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
    margin: 18px 0 0;
  }
  .stats div {
    padding: 12px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border);
  }
  dt {
    color: var(--muted);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  dd {
    margin: 4px 0 0;
    color: var(--text-strong);
    font-size: 16px;
    font-weight: 700;
  }
  .not-installed {
    padding: 18px;
    border-radius: 12px;
    border: 1px dashed var(--border-strong);
    text-align: center;
  }
  .not-installed strong {
    color: var(--text-strong);
    font-size: 16px;
  }
  .not-installed .note {
    margin: 6px 0 12px;
  }
  /* Short windows (the modal's compact header, GameModal): keep room under the stats when a
     note stands below the running button. */
  @media (max-height: 640px) {
    .fixed {
      padding-top: 14px;
    }
    .launch-btn {
      height: 46px;
    }
    .stats {
      margin-top: 10px;
    }
    .stats div {
      padding: 8px 10px;
    }
  }
</style>
