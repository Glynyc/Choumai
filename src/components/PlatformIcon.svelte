<!-- Our own small platform badge: a rounded box with a short code (no third-party logos). -->
<script lang="ts">
  import { platformName } from "../lib/format";

  let { code }: { code: string } = $props();
  const SHORT: Record<string, string> = { win: "WIN", lin: "LIN", mac: "MAC", and: "AND", ios: "iOS", swi: "NSW", web: "WEB", psv: "VITA", ps4: "PS4", ps5: "PS5", ps3: "PS3", ps2: "PS2", psp: "PSP", nds: "NDS", n3d: "3DS", dvd: "DVD" };
  const label = $derived(SHORT[code] ?? code.toUpperCase().slice(0, 4));
</script>

<svg class="plat" viewBox="0 0 34 16" width="34" height="16" role="img" aria-label={platformName(code)}>
  <title>{platformName(code)}</title>
  <rect x="0.5" y="0.5" width="33" height="15" rx="4" fill="none" stroke="currentColor" stroke-opacity="0.45" />
  <text x="17" y="11.5" text-anchor="middle" font-size="8.5" font-weight="700" fill="currentColor">{label}</text>
</svg>

<style>
  .plat {
    flex: none;
    color: var(--muted);
  }
</style>
