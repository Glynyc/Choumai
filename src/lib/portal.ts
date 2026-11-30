// Svelte action: moves a floating element (dropdown menu, popover, dialog) out
// of its local stacking context, with `position: fixed`.
//
// Why: ancestors with `backdrop-filter`, `transform`, `filter` or `overflow`
// create new stacking contexts or containing blocks. A menu nested inside one
// can end up hidden behind sibling panels or clipped. Moving it to a root
// that has none of those properties avoids that entirely.
//
// The target is the closest ancestor marked `data-portal-root` (the modal
// overlay), falling back to <body>. Use it on the single root element of an
// {#if} block so Svelte can still remove the node after it has been moved.
//
// With an `anchor`, the node is placed next to it and follows it on scroll and
// resize. Without one (dialogs), only the move happens and CSS positions it.

export interface PortalOptions {
  /** Element the floating node is positioned against. Omit for dialogs. */
  anchor?: HTMLElement | undefined;
  /** Gap between anchor and floating node, in px. */
  offset?: number;
  /** Align the floating node's left or right edge with the anchor's. */
  align?: "start" | "end";
}

const MARGIN = 8;

export function portal(node: HTMLElement, options: PortalOptions = {}) {
  let opts = options;
  const target = node.parentElement?.closest<HTMLElement>("[data-portal-root]") ?? document.body;
  target.appendChild(node);

  node.style.position = "fixed";
  node.style.zIndex = "1000";

  function place() {
    const anchor = opts.anchor;
    if (!anchor || !anchor.isConnected) return;
    const offset = opts.offset ?? 6;
    const a = anchor.getBoundingClientRect();
    const w = node.offsetWidth;
    const h = node.offsetHeight;
    const vw = window.innerWidth;
    const vh = window.innerHeight;

    // Open downwards. Flip upwards only when it doesn't fit below but fits above.
    let top = a.bottom + offset;
    if (top + h > vh - MARGIN && a.top - offset - h >= MARGIN) top = a.top - offset - h;

    let left = opts.align === "end" ? a.right - w : a.left;
    left = Math.min(Math.max(left, MARGIN), vw - w - MARGIN);

    node.style.top = `${Math.round(top)}px`;
    node.style.left = `${Math.round(left)}px`;
  }

  place();
  // Capture phase so scrolling inside the modal (not just the window) re-places it.
  window.addEventListener("scroll", place, true);
  window.addEventListener("resize", place);
  const ro = new ResizeObserver(place);
  ro.observe(node);

  return {
    update(next: PortalOptions = {}) {
      opts = next;
      place();
    },
    destroy() {
      window.removeEventListener("scroll", place, true);
      window.removeEventListener("resize", place);
      ro.disconnect();
      node.remove();
    },
  };
}
