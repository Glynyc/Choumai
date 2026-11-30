// Route checklists (Phase 7): small pure helpers, tested in routes.test.ts.

/** "2/5 routes" for cards and the modal; null when the game has no routes. */
export function routeProgress(done: number, total: number): { text: string; complete: boolean } | null {
  if (total <= 0) return null;
  return { text: `${done}/${total} ${total === 1 ? "route" : "routes"}`, complete: done >= total };
}

/** A copy of `items` with the item at `from` moved to `to` (indices clamped). */
export function moveItem<T>(items: readonly T[], from: number, to: number): T[] {
  const out = items.slice();
  if (from < 0 || from >= out.length) return out;
  const target = Math.max(0, Math.min(out.length - 1, to));
  const [item] = out.splice(from, 1);
  out.splice(target, 0, item);
  return out;
}

/**
 * Where a dragged row lands: the number of other rows whose vertical middle is above
 * the pointer. `mids` are the middles of the rows other than the dragged one, top to bottom.
 */
export function dropIndex(mids: readonly number[], pointerY: number): number {
  let i = 0;
  while (i < mids.length && pointerY > mids[i]) i++;
  return i;
}

/** True if both lists hold the same ids in the same order. */
export function sameOrder(a: readonly number[], b: readonly number[]): boolean {
  return a.length === b.length && a.every((x, i) => x === b[i]);
}

/** How many Continue playing cards fit in one row of `width` px. At least 1, at most `max`. */
export function cardsPerRow(width: number, minCard: number, gap: number, max: number): number {
  if (width <= 0) return Math.min(max, 1);
  return Math.max(1, Math.min(max, Math.floor((width + gap) / (minCard + gap))));
}
