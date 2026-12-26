<script>
  // Guest links (/s/<token>): who can read a series without an account. With `series`, that series' links and a form
  // for a new one; without, every link (More › Shared links). A link is shown, copied and removed here; a guest
  // can never change anything.
  import { api } from "./api.js";
  import Icon from "./Icon.svelte";

  /** @type {{ series?: { id: number, title: string, onDisk: number } }} */
  let { series } = $props();

  /** @type {any[]} */
  let shares = $state([]);
  let now = $state(Date.now() / 1000);
  let loaded = $state(false);
  let note = $state("");
  // The new link's choices.
  let expires = $state("week");
  let password = $state("");
  let download = $state(true);
  let creating = $state(false);
  /** The link just made or copied, to say so on its row. */
  let copied = $state("");

  const EXPIRY = /** @type {const} */ ([
    ["day", "1 day", 86400],
    ["week", "1 week", 7 * 86400],
    ["month", "1 month", 30 * 86400],
    ["never", "Never", null],
  ]);

  async function load() {
    try {
      const r = await api.shares(series?.id);
      shares = r.shares;
      now = r.now;
      note = "";
    } catch (e) {
      note = /** @type {Error} */ (e).message;
    } finally {
      loaded = true;
    }
  }
  load();

  /** @param {string} token */
  const linkOf = (token) => `${location.origin}/s/${token}/`;

  /** @param {string} token */
  async function copy(token) {
    const url = linkOf(token);
    try {
      await navigator.clipboard.writeText(url);
      copied = token;
      setTimeout(() => copied === token && (copied = ""), 2500);
    } catch {
      // No clipboard (plain HTTP): select the address so it can be copied by hand.
      const el = /** @type {HTMLInputElement|null} */ (document.getElementById(`share-${token}`));
      el?.focus();
      el?.select();
    }
  }

  /** @param {SubmitEvent} e */
  async function create(e) {
    e.preventDefault();
    if (!series || creating) return;
    creating = true;
    try {
      const secs = EXPIRY.find(([k]) => k === expires)?.[2] ?? null;
      const s = await api.createShare(series.id, { password: password || undefined, download, expires_in: secs });
      password = "";
      await load();
      await copy(s.token);
    } catch (err) {
      note = /** @type {Error} */ (err).message;
    } finally {
      creating = false;
    }
  }

  /** @param {any} s */
  async function toggleDownload(s) {
    try {
      await api.updateShare(s.token, { download: !s.download });
      await load();
    } catch (e) {
      note = /** @type {Error} */ (e).message;
    }
  }

  /** @param {any} s */
  async function remove(s) {
    if (!confirm(`Remove this link? Whoever has it can no longer open ${s.series_title}.`)) return;
    try {
      await api.deleteShare(s.token);
      await load();
    } catch (e) {
      note = /** @type {Error} */ (e).message;
    }
  }

  /** "in 6 days", "expired", "never expires" @param {number|null} at */
  function expiry(at) {
    if (at == null) return "Never expires";
    const left = at - now;
    if (left <= 0) return "Expired";
    if (left < 3600) return `Expires in ${Math.ceil(left / 60)} min`;
    if (left < 86400) return `Expires in ${Math.round(left / 3600)} h`;
    const d = Math.round(left / 86400);
    return `Expires in ${d} day${d === 1 ? "" : "s"}`;
  }
  /** @param {any} s */
  const gone = (s) => s.expires_at != null && s.expires_at <= now;
  /** @param {number|null} at */
  const seen = (at) => (at ? new Date(at * 1000).toLocaleDateString([], { day: "numeric", month: "short" }) : "");
</script>

{#if series}
  <form class="new" onsubmit={create}>
    <p class="intro">
      Anyone with the link can read <strong>{series.title}</strong> without an account.
      {#if series.onDisk === 0}
        <span class="warn">None of its chapters are on disk yet, and guests only see those: download some first.</span>
      {:else}
        They see the {series.onDisk} chapter{series.onDisk === 1 ? "" : "s"} on disk, nothing else of your library.
      {/if}
    </p>
    <fieldset>
      <legend class="label">Expires</legend>
      <div class="seg" role="radiogroup">
        {#each EXPIRY as [k, label] (k)}
          <label class={{ on: expires === k }}><input type="radio" name="expires" value={k} bind:group={expires} />{label}</label>
        {/each}
      </div>
    </fieldset>
    <label class="pw">
      <span class="label">Password <span class="opt">(optional)</span></span>
      <input type="password" bind:value={password} autocomplete="new-password" placeholder="No password" />
    </label>
    <label class="check"><input type="checkbox" bind:checked={download} /><span>Guests can download the chapters (CBZ)</span></label>
    <button class="btn primary" disabled={creating}><Icon name="share" size={16} />{creating ? "Making the link…" : "Create link"}</button>
  </form>
{/if}

{#if note}<p class="note" role="alert">{note}</p>{/if}

{#if loaded}
  {#if shares.length}
    {#if series}<h3 class="label head">Links to this series</h3>{/if}
    <ul class="shares">
      {#each shares as s (s.token)}
        <li class={{ gone: gone(s) }}>
          {#if !series}<a class="title" href="/series/{s.series_id}">{s.series_title}</a>{/if}
          <div class="url">
            <input id="share-{s.token}" class="mono" readonly value={linkOf(s.token)} aria-label="Link" onfocus={(e) => e.currentTarget.select()} />
            <button class="btn icon" type="button" onclick={() => copy(s.token)} aria-label="Copy the link" title="Copy the link"><Icon name={copied === s.token ? "check" : "copy"} size={16} /></button>
          </div>
          <div class="facts label">
            <span class={{ bad: gone(s) }}>{expiry(s.expires_at)}</span>
            {#if s.has_password}<span><Icon name="lock" size={12} /> Password</span>{/if}
            <span>{s.download ? "Downloads on" : "Reading only"}</span>
            <span>{s.visits ? `Opened ${s.visits}× · last ${seen(s.last_visit)}` : "Not opened yet"}</span>
          </div>
          <div class="row-actions">
            {#if copied === s.token}<span class="copied" role="status">Copied</span>{/if}
            <button class="linkish" type="button" onclick={() => toggleDownload(s)}>{s.download ? "Turn downloads off" : "Allow downloads"}</button>
            <button class="linkish bad" type="button" onclick={() => remove(s)}><Icon name="trash" size={13} />Remove</button>
          </div>
        </li>
      {/each}
    </ul>
  {:else if !series}
    <div class="empty"><h2>No shared links</h2><p>Share a series from its page (the link button next to Continue).</p></div>
  {/if}
{/if}

<style>
  .new {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 4px 20px 18px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .intro {
    margin: 0;
    font-size: 14px;
    color: var(--muted);
  }
  .intro strong {
    color: var(--ink);
    font-weight: 500;
  }
  .warn {
    color: var(--warn);
  }
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .seg {
    display: flex;
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .seg label {
    flex: 1;
    white-space: nowrap;
    text-align: center;
    padding: 7px 4px;
    font-size: 13px;
    color: var(--muted);
    cursor: pointer;
  }
  .seg label + label {
    border-left: 1px solid var(--rule-soft);
  }
  .seg label.on {
    background: var(--ink);
    color: var(--panel);
  }
  .seg input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .seg label:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .pw {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .opt {
    text-transform: none;
    letter-spacing: 0;
    color: var(--faint);
  }
  .pw input,
  .url input {
    font: inherit;
    font-size: 14px;
    padding: 8px 10px;
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
    background: var(--panel);
    color: var(--ink);
    min-width: 0;
  }
  .check {
    display: flex;
    gap: 10px;
    align-items: center;
    font-size: 14px;
    color: var(--text);
    cursor: pointer;
  }
  .check input {
    width: 17px;
    height: 17px;
    margin: 0;
    accent-color: var(--accent);
  }
  .new .btn {
    align-self: flex-start;
  }
  .note {
    margin: 10px 20px;
    color: var(--bad);
    font-size: 13px;
  }
  .head {
    margin: 18px 20px 4px;
  }
  .shares {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .shares li {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 14px 20px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .shares li.gone {
    opacity: 0.6;
  }
  .title {
    font-size: 15px;
    font-weight: 500;
    color: var(--ink);
    text-decoration: none;
  }
  .title:hover {
    text-decoration: underline;
  }
  .url {
    display: flex;
    gap: 6px;
  }
  .url input {
    flex: 1;
    font-family: var(--mono);
    font-size: 12px;
    color: var(--muted);
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    color: var(--faint);
  }
  .facts span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .facts .bad,
  .linkish.bad {
    color: var(--bad);
  }
  .row-actions {
    display: flex;
    align-items: center;
    gap: 16px;
    justify-content: flex-end;
  }
  .copied {
    margin-right: auto;
    font-size: 13px;
    color: var(--ok);
  }
  .linkish {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    border: 0;
    padding: 0;
    background: none;
    font: inherit;
    font-size: 13px;
    color: var(--accent);
    cursor: pointer;
  }
  .linkish:hover {
    text-decoration: underline;
  }
</style>
