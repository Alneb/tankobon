<script>
  // More: settings that belong to this browser (the theme) and to the server (the library), and what this is.
  import { api, incognito, setIncognito } from "../lib/api.js";
  import { applyTheme, getTheme } from "../lib/theme.js";
  import Icon from "../lib/Icon.svelte";
  import { viewer } from "../lib/base.js";

  let theme = $state(getTheme());
  let hidden = $state(incognito());
  /** @type {any} */
  let about = $state(null);
  let scanning = $state(false);
  let result = $state("");

  api.about().then((a) => (about = a)).catch(() => {});
  /** @type {{ waiting: number, failed: number }|null} */
  let dl = $state(null);
  if (!viewer.readonly) api
    .downloads()
    .then((/** @type {{ items: { state: string }[] }} */ r) => (dl = { waiting: r.items.filter((i) => i.state !== "error").length, failed: r.items.filter((i) => i.state === "error").length }))
    .catch(() => {});

  async function scan() {
    scanning = true;
    try {
      const r = await api.scan();
      result = `${r.series} series · ${r.new_series} new series · ${r.new_chapters} new chapters` + (r.missing_chapters ? ` · ${r.missing_chapters} chapters gone from the folder` : "");
    } catch (e) {
      result = `Could not scan: ${/** @type {Error} */ (e).message}`;
    } finally {
      scanning = false;
    }
  }
</script>

<header><h1>More</h1></header>

{#if !viewer.readonly}
<nav class="links" aria-label="More">
  <a href="/more/downloads">
    <Icon name="download" />
    <span class="ltext">Downloads<span class="lsub">{dl ? (dl.waiting || dl.failed ? [dl.waiting ? `${dl.waiting} waiting` : "", dl.failed ? `${dl.failed} failed` : ""].filter(Boolean).join(" · ") : "Nothing waiting") : ""}</span></span>
    <Icon name="next" />
  </a>
  <a href="/more/updates">
    <Icon name="refresh" />
    <span class="ltext">Library updates<span class="lsub">How often, which series, downloading new chapters</span></span>
    <Icon name="next" />
  </a>
  <a href="/more/prepare">
    <Icon name="scissors" />
    <span class="ltext">Prepare<span class="lsub">Raw volumes, cut into chapters for the library</span></span>
    <Icon name="next" />
  </a>
  <a href="/more/shares">
    <Icon name="share" />
    <span class="ltext">Shared links<span class="lsub">Series opened to guests, without an account</span></span>
    <Icon name="next" />
  </a>
  <a href="/more/categories">
    <Icon name="tag" />
    <span class="ltext">Categories<span class="lsub">Library tabs: add, rename, order</span></span>
    <Icon name="next" />
  </a>
</nav>
{/if}

<section>
  <h2 class="label">Appearance</h2>
  <div class="choice" role="radiogroup" aria-label="Theme">
    {#each [["system", "Same as the system"], ["light", "Light"], ["dark", "Dark"]] as [v, label] (v)}
      <label class={{ on: theme === v }}>
        <input type="radio" name="theme" value={v} bind:group={theme} onchange={() => applyTheme(/** @type {any} */ (v))} />{label}
      </label>
    {/each}
  </div>
</section>

{#if viewer.readonly}
<section>
  <h2 class="label">Reading</h2>
  <p>Your account can read here. Where you are in each chapter is kept in this browser only.</p>
</section>
{:else}
<section>
  <h2 class="label">Reading</h2>
  <label class="toggle">
    <input type="checkbox" bind:checked={hidden} onchange={() => setIncognito(hidden)} />
    <span><strong>Incognito</strong><br />Reading in this browser keeps your place and read marks, but adds nothing to History.</span>
  </label>
</section>

<section>
  <h2 class="label">Library</h2>
  <p>Read the library folder again: new series and chapters are added, and chapters whose files went away are hidden (where you were in them is kept).</p>
  <div class="row">
    <button class="btn" onclick={scan} disabled={scanning}>{scanning ? "Scanning…" : "Scan the library folder"}</button>
  </div>
  {#if result}<p class="mono result" role="status">{result}</p>{/if}
</section>
{/if}

<section>
  <h2 class="label">About</h2>
  <p>tankobon {about?.version ?? ""} · a manga server · AGPL-3.0</p>
</section>

<style>
  .links {
    display: flex;
    flex-direction: column;
    border-bottom: 1px solid var(--rule-soft);
    max-width: 720px;
  }
  .links a {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 12px 28px;
    color: var(--muted);
    text-decoration: none;
  }
  .links a:hover {
    background: var(--hover);
  }
  .ltext {
    flex: 1;
    display: flex;
    flex-direction: column;
    font-size: 14px;
    color: var(--ink);
  }
  .lsub {
    font-size: 12px;
    color: var(--muted);
  }
  @media (max-width: 760px) {
    .links a {
      padding-left: 16px;
      padding-right: 16px;
    }
  }
  .toggle {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    font-size: 14px;
    color: var(--muted);
    cursor: pointer;
  }
  .toggle strong {
    color: var(--ink);
    font-weight: 500;
  }
  .toggle input {
    width: 18px;
    height: 18px;
    margin: 2px 0 0;
    accent-color: var(--accent);
  }
  header {
    padding: 18px 28px;
    border-bottom: 1px solid var(--rule);
  }
  h1 {
    margin: 0;
    font-size: 24px;
    font-weight: 600;
    color: var(--ink);
  }
  section {
    padding: 20px 28px;
    border-bottom: 1px solid var(--rule-soft);
    max-width: 720px;
  }
  h2 {
    margin: 0 0 12px;
  }
  p {
    margin: 0 0 12px;
    color: var(--muted);
    font-size: 14px;
  }
  .choice {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .choice label {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
    cursor: pointer;
    font-size: 14px;
  }
  .choice label.on {
    border-color: var(--accent);
    color: var(--ink);
  }
  .choice input {
    accent-color: var(--accent);
    margin: 0;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .result {
    margin-top: 12px;
    font-size: 12px;
  }
  @media (max-width: 760px) {
    header,
    section {
      padding-left: 16px;
      padding-right: 16px;
    }
  }
</style>
