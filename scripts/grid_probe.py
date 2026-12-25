#!/usr/bin/env python3
"""Loads the library page in WebKitGTK (the engine Tauri uses on Linux), runs one
scenario, measures the cover grid and prints the measurements as JSON.

Driven by scripts/check-grid-inner.mjs, which starts the dev server with `?mock`
and a headless kwin_wayland (inside check-grid.mjs's private D-Bus/HOME sandbox)
for this to draw into. Needs python3-gobject and
webkit2gtk4.1 (both already required to build Tauri on Fedora).

usage: grid_probe.py URL WIDTH HEIGHT SCENARIO [PNG]
  SCENARIO: initial | switch (list view, then back to grid) | long (long unbroken titles)
            | modal (opens game 1 and runs src/dev/layout-check.ts on its right panel)
            | confirm (runs src/dev/confirm-check.ts: confirm dialogs asked in quick succession)
            | hover[:noglow][:nolift][:layers] (hovers one card with JPEG covers of several
              natural sizes and compares what WebKitGTK really drew for its neighbours
              before, during and after the lift; PNG is then a file name prefix)
"""
import json
import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("WebKit2", "4.1")
from gi.repository import GLib, Gtk, WebKit2  # noqa: E402

URL, W, H, SCENARIO = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
PNG = sys.argv[5] if len(sys.argv) > 5 else None

# Body of an async JS function; `scenario` is passed in as an argument.
MEASURE = r"""
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
if (scenario === "modal") {
  const until = Date.now() + 10000;
  while (Date.now() < until && !window.__choumaiCheckModal) await sleep(100);
  if (!window.__choumaiCheckModal) return { error: "layout check not loaded (needs ?mock in a dev build)" };
  return await window.__choumaiCheckModal();
}
if (scenario === "confirm") {
  const until = Date.now() + 10000;
  while (Date.now() < until && !window.__choumaiCheckConfirm) await sleep(100);
  if (!window.__choumaiCheckConfirm) return { error: "confirm check not loaded (needs ?mock in a dev build)" };
  return await window.__choumaiCheckConfirm();
}
const findGrid = () => document.querySelector('[data-testid="cover-grid"]');
const until = Date.now() + 10000;
let grid;
while (Date.now() < until && !(grid = findGrid())?.children.length) await sleep(100);
if (!grid) return { error: "no cover grid found" };

if (scenario === "switch") {
  document.querySelector('button[title="List view"]').click();
  await sleep(300);
  if (findGrid()) return { error: "list view did not replace the grid" };
  document.querySelector('button[title="Grid view"]').click();
  await sleep(300);
  grid = findGrid();
  if (!grid) return { error: "grid did not come back after switching views" };
} else if (scenario === "long") {
  // Scanned games are named after their folder: long, often without spaces.
  const titles = grid.querySelectorAll(".title");
  titles[1].textContent = "Kimi_to_Kanojo_no_Koi_Steam_Edition_v1.0.4_ENG_Uncensored_Full";
  titles[4].textContent = "AVeryLongScannedFolderNameWithoutAnySpaces";
}

const imgs = [...grid.querySelectorAll("img")];
imgs.forEach((i) => (i.loading = "eager"));
await Promise.all(imgs.map((i) => (i.complete ? 0 : new Promise((r) => (i.onload = i.onerror = r)))));
await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));

const box = (e) => {
  const r = e.getBoundingClientRect();
  return { x: r.left, y: r.top, w: r.width, h: r.height };
};
const cs = getComputedStyle(grid);
return {
  viewport: [innerWidth, innerHeight],
  display: cs.display,
  columns: cs.gridTemplateColumns,
  grid: box(grid),
  cards: [...grid.children].map((c) => {
    const img = c.querySelector(".cover-img");
    return {
      card: box(c),
      cover: box(c.querySelector(".cover") ?? c),
      blurred: !!img?.classList.contains("blurred"),
      filter: img ? getComputedStyle(img).filter : "none",
      // A blurred cover must be clipped by its frame and sit on its own layer (no edge flashes).
      framed: (() => {
        const f = img?.parentElement;
        if (!f || !f.classList.contains("cover-frame")) return false;
        const cs = getComputedStyle(f);
        return cs.overflow === "hidden" && cs.transform !== "none";
      })(),
    };
  }),
};
"""

result = {"error": "timed out"}


def finish(*_):
    Gtk.main_quit()
    return False


def on_load(view, event):
    if event == WebKit2.LoadEvent.FINISHED:
        args = GLib.Variant("a{sv}", {"scenario": GLib.Variant("s", SCENARIO)})
        view.call_async_javascript_function(MEASURE, -1, args, None, None, None, on_measured)


def on_measured(view, res):
    global result
    try:
        result = json.loads(view.call_async_javascript_function_finish(res).to_json(0))
    except GLib.Error as e:
        result = {"error": f"javascript: {e.message}"}
    if PNG:
        view.get_snapshot(WebKit2.SnapshotRegion.VISIBLE, WebKit2.SnapshotOptions.NONE, None, on_snapshot)
    else:
        finish()


def on_snapshot(view, res):
    try:
        view.get_snapshot_finish(res).write_to_png(PNG)
    except GLib.Error as e:
        result["snapshotError"] = e.message
    finish()


if SCENARIO.split(":")[0] == "hover":
    import os

    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import grid_hover

    grid_hover.run(URL, W, H, SCENARIO, PNG)
    sys.exit(0)

win = Gtk.Window()
win.set_default_size(W, H)
# Ephemeral: no cookies, cache or storage written anywhere.
view = WebKit2.WebView.new_with_context(WebKit2.WebContext.new_ephemeral())
view.connect("load-changed", on_load)
win.add(view)
win.show_all()
view.load_uri(URL + ("&open=1" if SCENARIO == "modal" else ""))
GLib.timeout_add_seconds(30, finish)
Gtk.main()
print(json.dumps(result))
