<script lang="ts">
  import { untrack } from "svelte";
  import { api, errorText, pickExecutable, pickFolder } from "../lib/api";
  import { parseSteamAppId } from "../lib/steam";
  import type { Install, InstallPlatform } from "../lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Dialog from "./Dialog.svelte";

  let {
    install,
    onclose,
    onsaved,
    onarchived,
  }: { install: Install; onclose: () => void; onsaved: () => Promise<void>; onarchived: () => Promise<void> } = $props();

  // Draft copy taken when the dialog opens; nothing is saved until "Save".
  const initial = untrack(() => ({ ...install }));
  let name = $state(initial.name);
  let exePath = $state(initial.exePath);
  let workingDir = $state(initial.workingDir);
  let launchArgs = $state(initial.launchArgs);
  let platform = $state<InstallPlatform>(initial.platform);
  let envText = $state(
    Object.entries(initial.env)
      .map(([k, v]) => `${k}=${v}`)
      .join("\n"),
  );
  let wrapper = $state(initial.extraArgs);
  /** 0.5.0: a Steam app ID (or store link) makes this an install that launches through Steam. */
  let steamApp = $state(initial.steamAppId != null ? String(initial.steamAppId) : "");
  const steamId = $derived(parseSteamAppId(steamApp));
  const viaSteam = $derived(steamApp.trim() !== "");

  /** `KEY=value` per line; blank lines and `#` comments are skipped. */
  function parseEnv(text: string): Record<string, string> {
    const env: Record<string, string> = {};
    for (const [n, raw] of text.split("\n").entries()) {
      const line = raw.trim();
      if (!line || line.startsWith("#")) continue;
      const eq = line.indexOf("=");
      const key = eq > 0 ? line.slice(0, eq).trim() : "";
      if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(key)) throw new Error(`Environment line ${n + 1}: expected KEY=value`);
      env[key] = line.slice(eq + 1);
    }
    return env;
  }
  /** Until the user picks a platform, a new executable re-detects it (on save). */
  let platformTouched = $state(false);
  const PLATFORMS: { value: InstallPlatform; label: string }[] = [
    { value: "win", label: "Windows" },
    { value: "lin", label: "Linux" },
    { value: "mac", label: "macOS" },
    { value: "oth", label: "Other" },
  ];
  let saving = $state(false);
  let error = $state("");
  let confirmArchive = $state(false);

  async function browseExe() {
    const p = await pickExecutable();
    if (!p) return;
    // Keep the working dir in step if it was the old exe's folder.
    const oldDir = install.exePath.replace(/[\\/][^\\/]*$/, "");
    if (workingDir === oldDir || !workingDir) workingDir = p.replace(/[\\/][^\\/]*$/, "");
    exePath = p;
  }

  async function browseDir() {
    const p = await pickFolder("Working directory");
    if (p) workingDir = p;
  }

  async function save() {
    saving = true;
    error = "";
    try {
      const env = parseEnv(envText);
      await api.updateInstall(install.id, {
        name,
        exePath,
        workingDir,
        launchArgs,
        runner: install.runner,
        prefixMode: !install.prefixPath
          ? "shared"
          : /[\\/]prefixes[\\/]install-\d+$/.test(install.prefixPath)
            ? "separate"
            : "custom",
        japaneseLocale: install.japaneseLocale,
        platform: platformTouched || exePath.trim() === initial.exePath ? platform : null,
        prefixPath: install.prefixPath,
        env,
        extraArgs: wrapper,
        steamApp: steamApp.trim(),
      });
      await onsaved();
      onclose();
    } catch (e) {
      error = errorText(e);
      saving = false;
    }
  }
</script>

<Dialog title="Edit install" {onclose}>
  {#if error}<p class="error-box">{error}</p>{/if}
  <label class="field">
    <span>Name</span>
    <input bind:value={name} placeholder="e.g. English Steam release" />
  </label>
  <label class="field">
    <span>Steam app ID</span>
    <input class="mono" bind:value={steamApp} placeholder="optional: the number or the game's Steam store link" aria-describedby="steam-hint" />
  </label>
  <p class="hint" id="steam-hint">
    {#if viaSteam && steamId == null}
      That isn't a Steam app ID. Enter the number, or the game's Steam store link.
    {:else if viaSteam}
      This install launches through Steam (app {steamId}). The executable, working directory, environment variables and
      wrapper command below aren't used: Steam starts the game with its own settings. Launch arguments are passed on.
    {:else}
      Fill this in to launch the install through Steam instead of its executable.
    {/if}
  </p>
  <div class="field">
    <span>Executable{viaSteam ? " (not used with Steam)" : ""}</span>
    <div class="row">
      <input class="mono" bind:value={exePath} aria-label="Executable path" />
      <button class="btn" onclick={browseExe}>Browse…</button>
    </div>
  </div>
  <div class="field">
    <span>Working directory</span>
    <div class="row">
      <input class="mono" bind:value={workingDir} aria-label="Working directory" />
      <button class="btn" onclick={browseDir}>Browse…</button>
    </div>
  </div>
  <label class="field">
    <span>Launch arguments</span>
    <input class="mono" bind:value={launchArgs} placeholder="optional" />
  </label>
  <label class="field">
    <span>Platform</span>
    <select bind:value={platform} onchange={() => (platformTouched = true)}>
      {#each PLATFORMS as p (p.value)}<option value={p.value}>{p.label}</option>{/each}
    </select>
  </label>
  <label class="field">
    <span>Environment variables</span>
    <textarea class="mono" rows="3" bind:value={envText} placeholder={"One per line, e.g.\nDXVK_HUD=fps"}></textarea>
  </label>
  <label class="field">
    <span>Wrapper command</span>
    <input class="mono" bind:value={wrapper} placeholder="optional, e.g. gamemoderun or mangohud" />
  </label>
  <p class="hint">
    Environment variables apply on top of the runner's (they can override WINEDEBUG, PROTONPATH, …). The wrapper
    runs in front of the whole launch.
  </p>
  <p class="hint">
    The platform this install is built for. It's detected from the executable (.sh or a Linux binary → Linux,
    .exe → Windows){exePath.trim() !== initial.exePath && !platformTouched ? " and will be detected again for the new executable" : ""}.
  </p>

  {#snippet footer()}
    <button class="btn danger-ghost" onclick={() => (confirmArchive = true)}>Archive install</button>
    <span class="grow"></span>
    <button class="btn" onclick={onclose}>Cancel</button>
    <button class="btn primary" onclick={save} disabled={saving}>{saving ? "Saving…" : "Save"}</button>
  {/snippet}
</Dialog>

{#if confirmArchive}
  <ConfirmDialog
    title="Archive this install?"
    message={`"${install.name}" will be hidden from the Launching list. Its play sessions are kept and still count towards the game's total playtime.\n\nNo files on disk are touched.`}
    confirmLabel="Archive"
    danger
    oncancel={() => (confirmArchive = false)}
    onconfirm={async () => {
      await api.archiveInstall(install.id);
      confirmArchive = false;
      await onarchived();
    }}
  />
{/if}

<style>
  .grow {
    flex: 1;
  }
</style>
