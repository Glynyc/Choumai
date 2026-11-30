// Placeholder cover art for the Phase 1 prototype: deterministic SVG
// gradients with simple shapes, rendered as data URIs. No external assets.

function rng(seed: number) {
  let s = seed >>> 0;
  return () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 0x100000000;
  };
}

function esc(s: string) {
  return s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
}

function wrap(title: string, max = 14): string[] {
  const words = title.split(" ");
  const lines: string[] = [];
  let line = "";
  for (const w of words) {
    if ((line + " " + w).trim().length > max && line) {
      lines.push(line);
      line = w;
    } else {
      line = (line + " " + w).trim();
    }
  }
  if (line) lines.push(line);
  return lines.slice(0, 3);
}

export function makeCover(title: string, hueA: number, hueB: number, seed: number): string {
  const r = rng(seed);
  const circles = Array.from({ length: 7 }, () => {
    const cx = Math.round(r() * 400);
    const cy = Math.round(r() * 600);
    const rad = Math.round(30 + r() * 140);
    const op = (0.08 + r() * 0.22).toFixed(2);
    return `<circle cx="${cx}" cy="${cy}" r="${rad}" fill="hsl(${hueB} 80% 80%)" opacity="${op}"/>`;
  }).join("");
  const lines = wrap(title)
    .map((l, i) => `<tspan x="32" dy="${i === 0 ? 0 : 38}">${esc(l)}</tspan>`)
    .join("");

  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 600">
<defs>
<linearGradient id="g" x1="0" y1="0" x2="0.6" y2="1">
<stop offset="0" stop-color="hsl(${hueA} 55% 52%)"/>
<stop offset="1" stop-color="hsl(${hueB} 50% 18%)"/>
</linearGradient>
<linearGradient id="f" x1="0" y1="0" x2="0" y2="1">
<stop offset="0.5" stop-color="#000" stop-opacity="0"/>
<stop offset="1" stop-color="#000" stop-opacity="0.65"/>
</linearGradient>
</defs>
<rect width="400" height="600" fill="url(#g)"/>
${circles}
<rect width="400" height="600" fill="url(#f)"/>
<text x="32" y="${600 - 40 - (wrap(title).length - 1) * 38}" fill="#fff" font-family="Georgia, serif" font-size="34" font-weight="700">${lines}</text>
</svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

function hash(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return h >>> 0;
}

const cache = new Map<string, string>();

/** Placeholder cover derived from the title, until VNDB covers arrive in Phase 3. */
export function coverFor(title: string): string {
  let c = cache.get(title);
  if (!c) {
    const h = hash(title);
    const hueA = h % 360;
    c = makeCover(title, hueA, (hueA + 40 + ((h >> 9) % 80)) % 360, h);
    cache.set(title, c);
  }
  return c;
}
