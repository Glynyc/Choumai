"""The `hover` scenario of grid_probe.py (part of `npm run check:grid`).

Hovers one grid card and compares what WebKitGTK really drew (the widget's own composited
frame, not a flattened snapshot) for the cards around it before, during and after the lift.
A neighbour must not change just because another card is hovered.

Covers are replaced by JPEGs of several natural sizes, like VNDB's (the mock's are SVG).
The transition is slowed down so frames can be taken in the middle of it.
"""
import json

import cairo
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("WebKit2", "4.1")
from gi.repository import Gdk, GLib, Gtk, WebKit2  # noqa: E402

DURATION_MS = 1200
# Natural sizes of the test covers; 2:3 ones fit the frame exactly, the others are cropped.
SIZES = [[256, 384], [256, 362], [256, 400], [256, 340], [800, 1131], [256, 384], [256, 320], [300, 424]]

SETUP = r"""
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = Date.now() + 10000;
let grid;
while (Date.now() < until && !(grid = document.querySelector('[data-testid="cover-grid"]'))?.children.length) await sleep(100);
if (!grid) return { error: "no cover grid found" };
const cards = [...grid.children];
const { sizes, duration, noglow, nolift } = JSON.parse(cfg);
const cover = (w, h, i) => {
  const c = document.createElement("canvas");
  c.width = w; c.height = h;
  const x = c.getContext("2d");
  const g = x.createLinearGradient(0, 0, w, h);
  g.addColorStop(0, `hsl(${(i * 47) % 360} 60% 55%)`);
  g.addColorStop(1, `hsl(${(i * 47 + 90) % 360} 60% 25%)`);
  x.fillStyle = g; x.fillRect(0, 0, w, h);
  // Fine detail up to the very edge, so a shift or rescale of a pixel shows.
  x.fillStyle = "rgba(255,255,255,.75)";
  for (let k = 0; k < w; k += 8) x.fillRect(k, 0, 1, h);
  for (let k = 0; k < h; k += 8) x.fillRect(0, k, w, 1);
  x.strokeStyle = "#fff"; x.lineWidth = 2; x.strokeRect(1, 1, w - 2, h - 2);
  return c.toDataURL("image/jpeg", 0.92);
};
const natural = [];
await Promise.all(cards.map((c, i) => {
  const img = c.querySelector(".cover-img");
  if (!img) { natural.push(null); return 0; }
  const [w, h] = sizes[i % sizes.length];
  natural.push([w, h]);
  img.loading = "eager";
  return new Promise((r) => { img.onload = img.onerror = r; img.src = cover(w, h, i); });
}));
const st = document.createElement("style");
st.textContent = `.card .cover { transition-duration: ${duration}ms !important; }`
  + `.card.probe-hover.probe-hover .cover.cover { transform: translateY(-4px); border-color: rgba(143, 176, 219, 0.45); box-shadow: var(--glow); }`
  + (noglow ? `.card .cover.cover.cover { box-shadow: none !important; }` : "")
  + (nolift ? `.card .cover.cover.cover { transform: none !important; }` : "");
document.head.append(st);
window.scrollTo(0, 0);
await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
await sleep(400);
const box = (e) => { const r = e.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; };
const tracks = getComputedStyle(grid).gridTemplateColumns.split(" ").filter(Boolean).length;
return {
  viewport: [innerWidth, innerHeight], dpr: devicePixelRatio, tracks, natural,
  cards: cards.map((c) => ({
    card: box(c), cover: box(c.querySelector(".cover")), meta: box(c.querySelector(".meta")),
    blurred: !!c.querySelector(".cover-img.blurred"), layer: !!c.querySelector(".cover-frame.layer"),
    dimmed: !!c.querySelector(".cover.uninstalled"),
  })),
};
"""

STATE = r"""
const { target, mode } = JSON.parse(cfg);
const c = document.querySelector('[data-testid="cover-grid"]').children[target];
if (mode === "class-on") c.classList.add("probe-hover");
if (mode === "class-off") c.classList.remove("probe-hover");
return { hover: c.matches(":hover"), cls: c.classList.contains("probe-hover"), transform: getComputedStyle(c.querySelector(".cover")).transform };
"""


def run(url, w, h, scenario, prefix):
    flags = scenario.split(":")[1:]
    out = {"scenario": scenario, "frames": [], "errors": []}
    frames = {}

    win = Gtk.Window()
    win.set_default_size(w, h)
    view = WebKit2.WebView.new_with_context(WebKit2.WebContext.new_ephemeral())
    if "layers" in flags:
        view.get_settings().set_draw_compositing_indicators(True)
    win.add(view)
    win.show_all()

    def js(body, args, then):
        def done(v, res):
            try:
                then(json.loads(v.call_async_javascript_function_finish(res).to_json(0)))
            except GLib.Error as e:
                out["errors"].append(f"javascript: {e.message}")
                Gtk.main_quit()

        gargs = GLib.Variant("a{sv}", args)
        view.call_async_javascript_function(body, -1, gargs, None, None, None, done)

    def grab(name):
        a = view.get_allocation()
        s = cairo.ImageSurface(cairo.FORMAT_RGB24, a.width, a.height)
        view.draw(cairo.Context(s))
        s.flush()
        frames[name] = s
        if prefix:
            s.write_to_png(f"{prefix}-{name}.png")

    def motion(x, y):
        """A real pointer move over the page, so :hover applies. False if GDK can't make one here."""
        try:
            seat = Gdk.Display.get_default().get_default_seat()
            dev = seat.get_pointer() if seat else None
            if not dev:
                return False
            for kind in (Gdk.EventType.ENTER_NOTIFY, Gdk.EventType.MOTION_NOTIFY):
                ev = Gdk.Event.new(kind)
                sub = ev.crossing if kind == Gdk.EventType.ENTER_NOTIFY else ev.motion
                sub.window = view.get_window()
                sub.send_event = True
                sub.time = Gdk.CURRENT_TIME
                sub.x, sub.y = float(x), float(y)
                sub.x_root, sub.y_root = float(x), float(y)
                ev.set_device(dev)
                view.event(ev)
            return True
        except Exception as e:  # noqa: BLE001
            out["errors"].append(f"pointer event: {e}")
            return False

    def diff(a, b, box):
        """Pixels of `box` that differ between two frames."""
        stride, W_, H_ = a.get_stride(), a.get_width(), a.get_height()
        da, db = bytes(a.get_data()), bytes(b.get_data())
        x0, y0 = max(0, int(box["x"])), max(0, int(box["y"]))
        x1, y1 = min(W_, int(box["x"] + box["w"] + 0.999)), min(H_, int(box["y"] + box["h"] + 0.999))
        n = big = mx = 0
        bb = None
        cols = {}
        for y in range(y0, y1):
            ra, rb = da[y * stride + x0 * 4 : y * stride + x1 * 4], db[y * stride + x0 * 4 : y * stride + x1 * 4]
            if ra == rb:
                continue
            for i in range(0, len(ra), 4):
                d = max(abs(ra[i] - rb[i]), abs(ra[i + 1] - rb[i + 1]), abs(ra[i + 2] - rb[i + 2]))
                if d > 2:
                    x = x0 + i // 4
                    n += 1
                    big += d > 24
                    mx = max(mx, d)
                    bb = [x, y, x, y] if bb is None else [min(bb[0], x), min(bb[1], y), max(bb[2], x), max(bb[3], y)]
                    cols[x - x0] = cols.get(x - x0, 0) + 1
        half = (x1 - x0) / 2
        return {
            "changed": n, "strong": big, "max": mx,
            "bbox": bb and [bb[0] - x0, bb[1] - y0, bb[2] - x0, bb[3] - y0],
            "left": sum(v for k, v in cols.items() if k < half), "right": sum(v for k, v in cols.items() if k >= half),
            "size": [x1 - x0, y1 - y0],
        }

    geo = {}

    def after_setup(r):
        if r.get("error"):
            out["errors"].append(r["error"])
            return Gtk.main_quit()
        geo.update(r)
        n = r["tracks"]
        t = n // 2
        if len(r["cards"]) < t + n + 2:
            out["errors"].append(f"need two rows of cards, got {len(r['cards'])} in {n} columns")
            return Gtk.main_quit()
        geo["target"] = t
        geo["neighbours"] = {"left": t - 1, "right": t + 1, "below": t + n, "below-left": t + n - 1, "below-right": t + n + 1, "far": 0}
        grab("before")
        GLib.timeout_add(300, lambda: grab("before2") and False)
        GLib.timeout_add(400, hover_on)

    def hover_on():
        c = geo["cards"][geo["target"]]["cover"]
        real = motion(c["x"] + c["w"] / 2, c["y"] + c["h"] / 2)

        def check(st):
            out["hover"] = "pointer" if st["hover"] else "class"
            if not st["hover"]:
                js(STATE, {"cfg": GLib.Variant("s", json.dumps({"target": geo["target"], "mode": "class-on"}))}, lambda _s: schedule())
            else:
                schedule()

        GLib.timeout_add(60 if real else 0, lambda: js(STATE, {"cfg": GLib.Variant("s", json.dumps({"target": geo["target"], "mode": "get"}))}, check) and False)
        return False

    def schedule():
        d = DURATION_MS
        for name, at in (("in-early", d * 0.15), ("in-mid", d * 0.5), ("in-late", d * 0.85), ("on", d + 500), ("on-late", d + 1200)):
            GLib.timeout_add(int(at), lambda name=name: grab(name) and False)
        GLib.timeout_add(d + 1300, hover_off)

    def hover_off():
        if out["hover"] == "pointer":
            motion(2, 2)
        js(STATE, {"cfg": GLib.Variant("s", json.dumps({"target": geo["target"], "mode": "class-off"}))}, lambda _s: None)
        d = DURATION_MS
        for name, at in (("out-mid", d * 0.5), ("after", d + 500), ("after-late", d + 1200)):
            GLib.timeout_add(int(at), lambda name=name: grab(name) and False)
        GLib.timeout_add(d + 1400, report)
        return False

    def report():
        base = frames["before"]
        cards = geo["cards"]
        out.update({k: geo[k] for k in ("viewport", "dpr", "tracks", "target", "neighbours")})
        out["target_cover"] = cards[geo["target"]]["cover"]
        out["noise"] = diff(base, frames["before2"], {"x": 0, "y": 0, "w": base.get_width(), "h": base.get_height()})["changed"]
        out["blank"] = len(set(bytes(base.get_data())[:: 4 * 97])) < 3
        for who, i in geo["neighbours"].items():
            k = cards[i]
            entry = {"who": who, "index": i, "natural": geo["natural"][i], "cover": k["cover"], "dimmed": k["dimmed"], "layer": k["layer"], "frames": {}}
            for name in ("in-early", "in-mid", "in-late", "on", "on-late", "out-mid", "after", "after-late"):
                entry["frames"][name] = {"cover": diff(base, frames[name], k["cover"]), "meta": diff(base, frames[name], k["meta"])["changed"]}
            out["frames"].append(entry)
        Gtk.main_quit()
        return False

    def on_load(v, event):
        if event == WebKit2.LoadEvent.FINISHED:
            js(
                SETUP,
                {"cfg": GLib.Variant("s", json.dumps({"sizes": SIZES, "duration": DURATION_MS, "noglow": "noglow" in flags, "nolift": "nolift" in flags}))},
                after_setup,
            )

    view.connect("load-changed", on_load)
    view.load_uri(url)
    GLib.timeout_add_seconds(40, lambda: (out["errors"].append("timed out"), Gtk.main_quit()) and False)
    Gtk.main()
    print(json.dumps(out))
