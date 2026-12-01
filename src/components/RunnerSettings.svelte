<script lang="ts">
  import { untrack } from "svelte";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api, errorText, pickFolder } from "../lib/api";
  import { ui } from "../lib/stores/ui.svelte";
  import { appPlatform } from "../lib/stores/platform.svelte";
  import type { Install, InstallUpdate, PrefixMode, ProtonOption, Runner } from "../lib/types";

  // Edits the selected install's runner settings; each change saves immediately.
  let { install, onchanged }: { install: Install; onchanged: () => Promise<void> } = $props();

  // Local copies so the controls respond instantly. The parent re-creates this
  // component ({#key}) when the selected install changes.
  const initial = untrack(() => ({ ...install }));
  let runner = $state<Runner>(initial.runner);
  let prefixPath = $state<string | null>(initial.prefixPath);
  // A separate prefix lives in Choumai's prefixes folder; anything else is a custom path.
  let prefixMode = $state<PrefixMode>(
    !initial.prefixPath ? "shared" : /[\\/]prefixes[\\/]install-\d+$/.test(initial.prefixPath) ? "separate" : "custom",
  );
  let protonPath = $state(initial.protonPath ?? "GE-Proton");
  let japaneseLocale = $state(initial.japaneseLocale);
  let protons = $state<ProtonOption[]>([]);
  // Windows (Phase 6) runs every install natively: no compatibility layer, prefix or Proton.
  const onWindows = appPlatform.os === "windows";
  const wine = $derived(!onWindows && runner !== "native");
  const windowsOnNative = $derived(!onWindows && runner === "native" && install.platform === "win");

  $effect(() => {
    if (onWindows) return;
    api.listProtons().then((p) => (protons = p)).catch(() => {});
  });
  const protonOptions = $derived(
    protons.some((p) => p.value === protonPath) ? protons : [...protons, { value: protonPath, label: protonPath }],
  );

  async function save() {
    const update: InstallUpdate = {
      name: install.name,
      exePath: install.exePath,
      workingDir: install.workingDir,
      launchArgs: install.launchArgs,
      runner,
      prefixMode,
      prefixPath: prefixMode === "custom" ? prefixPath : null,
      protonPath: protonPath === "GE-Proton" ? "" : protonPath,
      japaneseLocale,
    };
    try {
      await api.updateInstall(install.id, update);
      await onchanged();
    } catch (e) {
      ui.toast(`Couldn't save runner settings: ${errorText(e)}`, "error");
    }
  }

  async function setPrefixMode(mode: PrefixMode, select: HTMLSelectElement) {
    if (mode === "custom") {
      const dir = await pickFolder("Wine prefix folder");
      if (!dir) {
        select.value = prefixMode; // cancelled: keep the current choice
        return;
      }
      prefixPath = dir;
    }
    prefixMode = mode;
    save();
  }

  async function setProton(value: string, select: HTMLSelectElement) {
    if (value === "__custom") {
      const dir = await pickFolder("Proton folder (contains the 'proton' script)");
      if (!dir) {
        select.value = protonPath;
        return;
      }
      value = dir;
    }
    protonPath = value;
    save();
  }

  async function openPrefix() {
    try {
      const dir = await api.prefixDir(install.id);
      // Reveal drive_c inside the prefix (the prefix itself if Wine hasn't set it up yet).
      await revealItemInDir(`${dir}/drive_c`).catch(() => revealItemInDir(dir));
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  async function tool(t: "winecfg" | "winetricks") {
    try {
      await api.runPrefixTool(install.id, t);
      ui.toast(`Started ${t}. The first start in a new prefix can take a minute.`);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }
</script>

<section class="runner">
  <h3>Runner <span class="for">for "{install.name}"</span></h3>

  {#if onWindows && install.platform === "lin"}
    <p class="warn">This is a Linux launcher, which can't run on Windows. Edit the install and pick the game's .exe.</p>
  {/if}

  {#if !onWindows}
  <label class="row">
    <span>Compatibility layer</span>
    <select
      value={runner}
      onchange={(e) => {
        runner = e.currentTarget.value as Runner;
        save();
      }}
    >
      <option value="umu">Proton (umu-launcher)</option>
      <option value="wine">Wine (system)</option>
      <option value="native">Native</option>
    </select>
  </label>
  {#if windowsOnNative}
    <p class="warn">This is a Windows build: choose Proton or Wine to run it.</p>
  {/if}

  {#if runner === "umu"}
    <label class="row">
      <span>Proton version</span>
      <select value={protonPath} onchange={(e) => setProton(e.currentTarget.value, e.currentTarget)}>
        {#each protonOptions as p (p.value)}<option value={p.value}>{p.label}</option>{/each}
        <option value="__custom">Other folder…</option>
      </select>
    </label>
  {/if}

  <label class="row">
    <span>Wine prefix</span>
    <select value={prefixMode} disabled={!wine} onchange={(e) => setPrefixMode(e.currentTarget.value as PrefixMode, e.currentTarget)}>
      <option value="shared">Shared prefix</option>
      <option value="separate">Separate prefix for this install</option>
      <option value="custom">Custom folder…</option>
    </select>
    {#if wine && prefixMode === "custom" && prefixPath}<small class="mono path" title={prefixPath}>{prefixPath}</small>{/if}
  </label>

  {#if wine}
    <div class="tools">
      <button class="btn small" onclick={openPrefix}>Open prefix</button>
      <button class="btn small" onclick={() => tool("winecfg")}>winecfg</button>
      <button class="btn small" onclick={() => tool("winetricks")}>winetricks</button>
    </div>
  {/if}
  {/if}

  <label class="toggle">
    <input
      type="checkbox"
      checked={japaneseLocale}
      onchange={(e) => {
        japaneseLocale = e.currentTarget.checked;
        save();
      }}
    />
    <span class="switch"></span>
    <span class="text">
      Japanese locale
      <small>{onWindows ? "Starts through Locale Emulator (Settings → Compatibility)" : "Runs with LANG=ja_JP.UTF-8"}</small>
    </span>
  </label>
</section>

<style>
  .runner {
    margin-top: 18px;
    padding-top: 16px;
    border-top: 1px solid var(--border);
  }
  h3 {
    margin: 0 0 12px;
    color: var(--muted);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .for {
    text-transform: none;
    letter-spacing: 0;
    font-weight: 400;
  }
  .row {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 12px;
    font-size: 13px;
  }
  .row span {
    color: var(--muted);
  }
  select {
    height: 36px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border-strong);
    background: rgba(20, 26, 39, 0.6);
  }
  select:disabled {
    opacity: 0.5;
  }
  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font-size: 11px;
  }
  .warn {
    margin: -4px 0 12px;
    color: #f3b574;
    font-size: 12px;
  }
  .tools {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: -2px 0 14px;
  }
  /* Positioned, so the hidden checkbox stays inside the panel's scroll area. */
  .toggle {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    cursor: pointer;
  }
  .toggle input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .switch {
    position: relative;
    flex-shrink: 0;
    width: 38px;
    height: 22px;
    border-radius: 11px;
    background: rgba(255, 255, 255, 0.14);
    transition: background 0.15s;
  }
  .switch::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    transition: transform 0.15s;
  }
  .toggle input:checked + .switch {
    background: var(--accent);
  }
  .toggle input:checked + .switch::after {
    transform: translateX(16px);
  }
  .toggle input:focus-visible + .switch {
    outline: 2px solid var(--accent-strong);
    outline-offset: 2px;
  }
  .text {
    display: flex;
    flex-direction: column;
  }
  small {
    color: var(--muted);
    font-size: 12px;
  }
</style>
