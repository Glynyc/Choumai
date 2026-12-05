<!-- Settings → Window (0.3.0): Start maximized and the optional system tray.
     The window's size and position are remembered without a setting (window.rs). -->
<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText } from "../lib/api";
  import { appPlatform } from "../lib/stores/platform.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { TrayStatus } from "../lib/types";

  let startMaximized = $state(false);
  let trayEnabled = $state(false);
  let trayClose = $state(true);
  let trayMinimize = $state(false);
  let status = $state<TrayStatus | null>(null);
  let applying = $state(false);

  onMount(async () => {
    try {
      const s = await api.getSettings();
      startMaximized = s.start_maximized === "true";
      trayEnabled = s.tray_enabled === "true";
      trayClose = s.tray_close !== "false";
      trayMinimize = s.tray_minimize === "true";
      status = await api.trayStatus();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  });

  async function save(key: string, value: boolean) {
    try {
      await api.setSetting(key, String(value));
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  async function setTray(on: boolean) {
    trayEnabled = on;
    applying = true;
    try {
      await api.setSetting("tray_enabled", String(on));
      status = await api.trayApply();
      if (on && !status.active) ui.toast("The tray icon couldn't be created. See Settings → Window.", "error");
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      applying = false;
    }
  }
</script>

<section class="card">
  <h2>Window</h2>
  <label class="check">
    <input
      type="checkbox"
      checked={startMaximized}
      onchange={(e) => {
        startMaximized = e.currentTarget.checked;
        save("start_maximized", startMaximized);
      }}
    />
    Start maximized
  </label>
  <p class="hint">
    Otherwise Choumai opens at the size it had when you closed it{appPlatform.os === "linux"
      ? " (on Wayland, the desktop decides where the window goes)"
      : ", in the same place"}. Press F11 for fullscreen.
  </p>

  <label class="check">
    <input type="checkbox" checked={trayEnabled} disabled={applying} onchange={(e) => setTray(e.currentTarget.checked)} />
    Show Choumai in the system tray
  </label>
  <p class="hint">
    The tray menu has Open, Continue playing and Quit. Playtime is tracked while Choumai is in the tray, and starting Choumai again
    brings its window back.
  </p>
  {#if status?.error}
    <p class="error-box" role="alert">{status.error}</p>
  {/if}

  {#if trayEnabled}
    <div class="sub">
      <label class="check">
        <input
          type="checkbox"
          checked={trayClose}
          disabled={!status?.active}
          onchange={(e) => {
            trayClose = e.currentTarget.checked;
            save("tray_close", trayClose);
          }}
        />
        Closing the window keeps Choumai running in the tray
      </label>
      <label class="check">
        <input
          type="checkbox"
          checked={trayMinimize && !status?.minimizeUnsupported}
          disabled={!status?.active || status?.minimizeUnsupported}
          onchange={(e) => {
            trayMinimize = e.currentTarget.checked;
            save("tray_minimize", trayMinimize);
          }}
        />
        Minimizing the window hides it to the tray
      </label>
      {#if status?.minimizeUnsupported}
        <p class="hint">Not available on Wayland: apps aren't told when their window is minimized. Close the window instead.</p>
      {/if}
    </div>
  {/if}
</section>

<style>
  .sub {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    margin: 4px 0 0 26px;
  }
  .sub .hint {
    margin: 0;
  }
</style>
