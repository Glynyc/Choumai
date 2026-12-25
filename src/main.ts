import { mount } from "svelte";
import "./styles/theme.css";
import App from "./App.svelte";

// Dev only: the Tauri window has no reload shortcut of its own. F5 / Ctrl+R / Ctrl+Shift+R
// reload the page (the dev server sends no-store, so a reload always refetches everything).
if (import.meta.env.DEV) {
  window.addEventListener(
    "keydown",
    (e) => {
      if (e.key === "F5" || ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "r")) {
        e.preventDefault();
        location.reload();
      }
    },
    { capture: true },
  );
}

// F11 toggles fullscreen (0.3.0), in dev and release builds.
window.addEventListener("keydown", (e) => {
  if (e.key === "F11" && !e.ctrlKey && !e.altKey && !e.metaKey) {
    e.preventDefault();
    import("@tauri-apps/api/core").then(({ invoke }) => invoke("toggle_fullscreen")).catch(() => {});
  }
});

async function start() {
  // Dev only: `?mock` swaps the Rust backend for demo data so the UI runs in a
  // plain browser (see src/dev/mock-backend.ts). Stripped from production builds.
  if (import.meta.env.DEV && new URLSearchParams(location.search).has("mock")) {
    const { installMockBackend } = await import("./dev/mock-backend");
    installMockBackend();
    const check = await import("./dev/layout-check");
    // Called by scripts/grid_probe.py (check:grid, scenario "modal").
    (window as unknown as Record<string, unknown>).__choumaiCheckModal =
      check.checkModalLayout;
    const confirmCheck = await import("./dev/confirm-check");
    // Called by scripts/grid_probe.py (check:grid, scenario "confirm").
    (window as unknown as Record<string, unknown>).__choumaiCheckConfirm = confirmCheck.checkConfirmDialogs;
    const params = new URLSearchParams(location.search);
    // `&hold=<ms>` (and `&layoutcheck`, `&confirmcheck`): a slow image (dev server only, see vite.config.ts) keeps
    // the load event pending so `firefox --headless --screenshot` captures async UI too.
    const hold = params.has("confirmcheck") ? 5000 : params.has("layoutcheck") ? 2500 : Number(params.get("hold")) || 0;
    if (hold) {
      const img = new Image();
      img.src = `/__dev/hold?ms=${hold}`;
      img.hidden = true;
      document.body.append(img);
    }
    if (params.has("layoutcheck")) setTimeout(() => check.showModalLayoutCheck(), 0);
    if (params.has("confirmcheck")) setTimeout(() => confirmCheck.showConfirmCheck(), 0);
  }
  mount(App, { target: document.getElementById("app")! });
  // The window starts hidden (no white flash): show it now that the app's DOM and theme CSS
  // exist, so its first paint is the UI. Not requestAnimationFrame: hidden pages get no
  // animation frames, so it would only fire after the backend's fallback timeout.
  setTimeout(() => {
    import("@tauri-apps/api/core").then(({ invoke }) => invoke("app_ready")).catch(() => {});
  }, 0);
}

start();
