// VNDB IDs typed or pasted by the user (mirrors `filters::parse_vn_id` in Rust).

/** "v17", "V17", "https://vndb.org/v17/chars" → "v17"; anything else → null. */
export function parseVnId(input: string): string | null {
  const s = input.trim();
  const i = s.lastIndexOf("vndb.org/");
  const tail = (i >= 0 ? s.slice(i + "vndb.org/".length) : s).split(/[/?#]/)[0];
  const m = /^[vV](\d{1,9})$/.exec(tail);
  if (!m) return null;
  const n = Number(m[1]);
  return n > 0 ? `v${n}` : null;
}

export type AddInput =
  | { kind: "empty" }
  /** One line: a title search, or an ID/link (VNDB search handles both). */
  | { kind: "search"; query: string }
  /** Several lines: one ID or link per line. */
  | { kind: "ids"; ids: string[]; invalid: string[] };

export function parseAddInput(text: string): AddInput {
  const lines = text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
  if (lines.length === 0) return { kind: "empty" };
  if (lines.length === 1) return { kind: "search", query: lines[0] };
  const ids: string[] = [];
  const invalid: string[] = [];
  for (const l of lines) {
    const id = parseVnId(l);
    if (!id) invalid.push(l);
    else if (!ids.includes(id)) ids.push(id);
  }
  return { kind: "ids", ids, invalid };
}
