// Dev only: layout assertions for the detail modal's right panel. Used by
// `npm run check:grid` (scenario "modal", in WebKitGTK) and by `?mock&open=1&layoutcheck`,
// which shows the result as a banner for browser screenshots.
//
// Rules: the panel itself never scrolls; at most one scroll area inside it (the runner
// area under the stats); the fixed part (selector, LAUNCH, stats) sits fully inside the
// panel and above the scroll area, before and after that area is scrolled to the bottom.

export interface ModalLayout {
  errors: string[];
  viewport: [number, number];
  panel: { h: number };
  fixed: { h: number };
  scroll: { h: number; content: number };
  compact: boolean;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
// Two frames, but never wait long: headless compositors may throttle frame callbacks.
const frame = () =>
  Promise.race([new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))), sleep(250)]);

function scrollable(el: Element): boolean {
  const o = getComputedStyle(el).overflowY;
  return (o === "auto" || o === "scroll") && el.scrollHeight > el.clientHeight + 1;
}

function describe(el: Element): string {
  return el.tagName.toLowerCase() + (el.className && typeof el.className === "string" ? `.${el.className.trim().split(/\s+/).join(".")}` : "");
}

const TOL = 1; // px

/** Finishes running animations (the modal's open fade/scale). Headless compositors can
 *  throttle animation frames so much that the transition is still running when we measure,
 *  and a scale transform moves every rect between two reads. Returns how many were running.
 *  Endless ones (the "Running"/"Starting…" dot) can't finish: they're paused instead, added
 *  to `paused` for the caller to resume, and not counted. */
function settleAnimations(paused: Set<Animation>): number {
  let finished = 0;
  for (const a of document.getAnimations()) {
    if (a.effect?.getComputedTiming().endTime === Infinity) {
      if (!paused.has(a)) {
        a.pause();
        paused.add(a);
      }
    } else if (a.playState === "running" || a.pending) {
      a.finish();
      finished++;
    }
  }
  return finished;
}

const px = (n: number) => n.toFixed(1);

export async function checkModalLayout(): Promise<ModalLayout> {
  const until = Date.now() + 10000;
  let panel: HTMLElement | null = null;
  while (Date.now() < until && !(panel = document.querySelector<HTMLElement>(".panel.right"))?.querySelector(".stats")) await sleep(50);
  // Let async content (Proton list, etc.) arrive, then stop any transition mid-way.
  await sleep(300);
  const paused = new Set<Animation>();
  const settled = settleAnimations(paused);
  await frame();
  const errors: string[] = [];
  const fixed = panel?.querySelector<HTMLElement>(".fixed");
  const scroll = panel?.querySelector<HTMLElement>(".scroll");
  if (!panel || !fixed || !scroll) {
    for (const a of paused) a.play();
    return {
      errors: ["modal right panel not found (.panel.right with .fixed and .scroll)"],
      viewport: [innerWidth, innerHeight],
      panel: { h: 0 },
      fixed: { h: 0 },
      scroll: { h: 0, content: 0 },
      compact: false,
    };
  }
  const p0 = panel;
  const oneColumn = getComputedStyle(scroll).overflowY === "visible";
  if (settleAnimations(paused) > 0) errors.push("animations were still starting after settling (measurements may be off)");

  // Positions relative to the panel, so transforms on ancestors don't matter.
  const rel = () => {
    const p = p0.getBoundingClientRect();
    const f = fixed.getBoundingClientRect();
    const s = scroll.getBoundingClientRect();
    return { panelH: p.height, fixedTop: f.top - p.top, fixedBottom: f.bottom - p.top, scrollTop: s.top - p.top, scrollBottom: s.bottom - p.top };
  };

  const verify = (when: string) => {
    const r = rel();
    if (p0.scrollHeight > p0.clientHeight + TOL) errors.push(`${when}: the panel itself overflows (scrollHeight ${p0.scrollHeight} > clientHeight ${p0.clientHeight})`);
    if (p0.scrollTop !== 0) errors.push(`${when}: the panel is scrolled (scrollTop ${p0.scrollTop})`);
    const areas = [p0, ...p0.querySelectorAll("*")].filter(scrollable);
    if (areas.length > 1) errors.push(`${when}: ${areas.length} scroll areas: ${areas.map(describe).join(", ")}`);
    if (areas.length === 1 && areas[0] !== scroll) errors.push(`${when}: the scroll area is ${describe(areas[0])}, not .scroll`);
    if (r.fixedTop < -TOL || r.fixedBottom > r.panelH + TOL)
      errors.push(`${when}: the fixed part (${px(r.fixedTop)}–${px(r.fixedBottom)}) leaves the panel (0–${px(r.panelH)})`);
    if (r.fixedBottom > r.scrollTop + TOL) errors.push(`${when}: the fixed part (bottom ${px(r.fixedBottom)}) overlaps the scroll area (top ${px(r.scrollTop)})`);
    if (!oneColumn && r.scrollBottom > r.panelH + TOL) errors.push(`${when}: the scroll area ends below the panel (${px(r.scrollBottom)} > ${px(r.panelH)})`);
    return r;
  };

  const rest = verify("at rest");
  const canScroll = !oneColumn && scroll.scrollHeight > scroll.clientHeight + TOL;
  if (canScroll) {
    scroll.scrollTop = scroll.scrollHeight;
    await frame();
    const r = verify("scrolled to the bottom");
    if (Math.abs(r.fixedTop - rest.fixedTop) > TOL)
      errors.push(`the fixed part moved when the runner area scrolled (top ${px(rest.fixedTop)} → ${px(r.fixedTop)} px from the panel top; runner scrollTop ${scroll.scrollTop})`);
    scroll.scrollTop = 0;
    await frame();
  }

  // Keyboard focus scrolls the nearest scrollable ancestor into view: it must be the
  // runner area, never the panel (which would slide the fixed part over the settings).
  const focusables = scroll.querySelectorAll<HTMLElement>("button, input, select, textarea, a[href]");
  for (const el of focusables) {
    el.focus();
    await frame();
    const r = rel();
    if (p0.scrollTop !== 0 || Math.abs(r.fixedTop - rest.fixedTop) > TOL) {
      errors.push(
        `focusing ${describe(el)} moved the panel (panel scrollTop ${p0.scrollTop}; fixed top ${px(rest.fixedTop)} → ${px(r.fixedTop)} px from the panel top)`,
      );
      p0.scrollTop = 0;
      break;
    }
  }
  (document.activeElement as HTMLElement | null)?.blur();
  scroll.scrollTop = 0;
  await frame();
  for (const a of paused) a.play();
  if (settled) console.info(`[choumai] layout check: finished ${settled} running animation(s) before measuring`);

  return {
    errors,
    viewport: [innerWidth, innerHeight],
    panel: { h: p0.clientHeight },
    fixed: { h: fixed.offsetHeight },
    scroll: { h: scroll.clientHeight, content: scroll.scrollHeight },
    compact: scroll.dataset.compact === "true",
  };
}

/** `?layoutcheck`: run the check and show the result as a banner. */
export async function showModalLayoutCheck() {
  const r = await checkModalLayout();
  const el = document.createElement("div");
  el.id = "layout-check";
  el.textContent =
    (r.errors.length ? `✗ ${r.errors.join(" | ")}` : "✓ modal layout OK") +
    ` · ${r.viewport.join("×")} · panel ${r.panel.h}px, fixed ${r.fixed.h}px, scroll ${r.scroll.h}/${r.scroll.content}px${r.compact ? " · compact" : ""}`;
  Object.assign(el.style, {
    position: "fixed", left: "0", right: "0", bottom: "0", zIndex: "9999", padding: "6px 12px",
    font: "13px monospace", color: "#fff", background: r.errors.length ? "#a33" : "#2a6",
  });
  document.body.append(el);
  console.info("[choumai] layout check", r);
}
