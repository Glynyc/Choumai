<!-- Settings → VNDB display preferences and refreshing (the account lives in VndbAccount). -->
<script lang="ts">
  import { library } from "../lib/stores/library.svelte";
  import { vndb } from "../lib/stores/vndb.svelte";

  let languages = $state(vndb.myLanguages);

  function saveLanguages() {
    const clean = languages
      .split(",")
      .map((s) => s.trim())
      .filter((s) => /^[a-zA-Z]{2,3}(-[a-zA-Z]{2,4})?$/.test(s))
      .join(",");
    languages = clean || "en";
    vndb.myLanguages = languages;
    vndb.save("my_languages", languages);
  }
</script>

<section class="card">
  <h2>VNDB</h2>
  <p class="hint">Data comes from vndb.org and is cached, so game details work offline.</p>

  <div class="field">
    <label for="langs">My languages</label>
    <input id="langs" class="input" bind:value={languages} onchange={saveLanguages} placeholder="en" />
    <p class="hint">Comma-separated VNDB codes (e.g. <span class="mono">en, ja</span>). These release groups start expanded, along with each VN's original language.</p>
  </div>

  <div class="row">
    <label class="check">
      <input
        type="checkbox"
        checked={vndb.blur.enabled}
        onchange={(e) => {
          vndb.blur.enabled = e.currentTarget.checked;
          vndb.save("nsfw_blur", String(vndb.blur.enabled));
        }}
      />
      Blur NSFW images
    </label>
    <select
      class="input"
      value={String(vndb.blur.threshold)}
      disabled={!vndb.blur.enabled}
      onchange={(e) => {
        vndb.blur.threshold = Number(e.currentTarget.value);
        vndb.save("nsfw_threshold", e.currentTarget.value);
      }}
      aria-label="Blur threshold"
    >
      <option value="0.5">Suggestive and explicit</option>
      <option value="1">Explicit-leaning (default)</option>
      <option value="1.5">Explicit only</option>
    </select>
  </div>
  <p class="hint">Applies to covers, release images and character images, using VNDB's image ratings.</p>

  <label class="check spaced">
    <input
      type="checkbox"
      checked={vndb.blur.adultCovers}
      onchange={(e) => {
        vndb.blur.adultCovers = e.currentTarget.checked;
        vndb.save("blur_adult_covers", String(vndb.blur.adultCovers));
      }}
    />
    Blur covers of 18+ games
  </label>
  <p class="hint">
    Uses the games' age rating instead of the image's: the highest minimum age of the release you own, or of all its
    releases if you don't own one. Works alongside the setting above. Blurred covers stay blurred on hover; open the
    game to show the image.
  </p>

  <label class="check spaced">
    <input type="checkbox" checked={library.hideBlacklisted} onchange={(e) => library.setHideBlacklisted(e.currentTarget.checked)} />
    Hide blacklisted games
  </label>
  <p class="hint">
    Games with the VNDB Blacklist label are left out of the library, tag counts and My Stats. To see them, tick the
    Blacklist label in the library's Filter menu, or use "Show them" there for now.
  </p>

  <label class="check spaced">
    <input
      type="checkbox"
      checked={vndb.hideSexualTags}
      onchange={(e) => {
        vndb.hideSexualTags = e.currentTarget.checked;
        vndb.save("hide_sexual_tags", String(vndb.hideSexualTags));
        library.refresh();
      }}
    />
    Hide sexual-content tags
  </label>
  <p class="hint">Hides VNDB's “Sexual content” tag group in game details and the library tag filter.</p>

  <div class="field">
    <label for="spoil">Spoilers</label>
    <select
      id="spoil"
      class="input"
      value={String(vndb.spoilerLevel)}
      onchange={(e) => {
        vndb.spoilerLevel = Number(e.currentTarget.value);
        vndb.save("spoiler_level", e.currentTarget.value);
      }}
    >
      <option value="0">Hide all spoilers</option>
      <option value="1">Show minor spoilers</option>
      <option value="2">Show all spoilers</option>
    </select>
  </div>

  <div class="row">
    <button class="btn" onclick={() => vndb.refresh(null)} disabled={vndb.running}>
      {vndb.running ? "Refreshing…" : "Refresh all from VNDB"}
    </button>
    {#if vndb.running}<button class="btn danger-ghost" onclick={() => vndb.cancel()}>Cancel</button>{/if}
  </div>
  <p class="hint">Updates every matched game: details, releases, characters, staff and images. Runs in the background.</p>
</section>

<style>
  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 14px 0 6px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 14px;
  }
  .spaced {
    margin-top: 14px;
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
</style>
