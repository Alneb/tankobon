<script>
  // A guest link (/s/<token>/): one shared series. A password first when it has one; then what the series is, its
  // chapters on disk, and (when the link allows it) downloads. A guest's reading stays in their browser.
  import { api, coverUrl, chLabel, plain, chapterFileUrl, seriesZipUrl } from "../lib/api.js";
  import { base } from "../lib/base.js";
  import Icon from "../lib/Icon.svelte";

  /** @type {"loading"|"locked"|"open"|"gone"|"error"} */
  let state = $state("loading");
  let error = $state("");
  /** @type {any} */
  let info = $state(null);
  /** @type {any} */
  let series = $state(null);
  /** @type {any[]} */
  let chapters = $state([]);
  let password = $state("");
  let wrong = $state("");
  let checking = $state(false);
  let expanded = $state(false);
  let newestFirst = $state(true);

  async function load() {
    try {
      info = await api.shareInfo();
      if (info.locked) {
        state = "locked";
        return;
      }
      const s = await api.series(info.series_id);
      series = s.series;
      chapters = s.chapters;
      document.title = `${series.title} · tankobon`;
      state = "open";
    } catch (e) {
      error = /** @type {Error} */ (e).message;
      state = /expired|removed|no such/.test(error) ? "gone" : "error";
    }
  }
  load();

  /** @param {SubmitEvent} e */
  async function unlock(e) {
    e.preventDefault();
    if (!password || checking) return;
    checking = true;
    wrong = "";
    try {
      await api.unlock(password);
      password = "";
      await load();
    } catch (err) {
      const m = /** @type {Error} */ (err).message;
      wrong = m === "wrong password" ? "That is not the password." : m.replace(/^./, (c) => c.toUpperCase());
    } finally {
      checking = false;
    }
  }

  // Where you are: the chapter begun, else the first unread after the last one read (as the owner's series page).
  const next = $derived.by(() => {
    const begun = chapters.find((c) => !c.read && c.last_page > 0);
    if (begun) return begun;
    let last = -1;
    chapters.forEach((c, i) => c.read && (last = i));
    return chapters.slice(last + 1).find((c) => !c.read) ?? chapters.find((c) => !c.read) ?? null;
  });
  const shown = $derived(newestFirst ? [...chapters].reverse() : chapters);
  const unread = $derived(chapters.filter((c) => !c.read).length);
  /** @param {any} c */
  const title = (c) => (c.number != null && !/\d/.test(c.name) ? `Chapter ${chLabel(c)}` : c.name);
  /** "Expires Thu 3 Dec" @param {number} secs */
  const until = (secs) => new Date(secs * 1000).toLocaleDateString([], { weekday: "short", day: "numeric", month: "short", year: "numeric" });
</script>

{#if state === "loading"}
  <div class="center" aria-busy="true"></div>
{:else if state === "locked"}
  <div class="center">
    <form class="lock" onsubmit={unlock}>
      <span class="brand">tankobon</span>
      <h1>This link has a password</h1>
      <p>Whoever sent it to you knows it.</p>
      <label class="pw">
        <span class="label">Password</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input type="password" bind:value={password} autocomplete="current-password" autofocus aria-invalid={wrong ? "true" : undefined} />
      </label>
      {#if wrong}<p class="wrong" role="alert">{wrong}</p>{/if}
      <button class="btn primary" disabled={!password || checking}>{checking ? "Checking…" : "Open"}</button>
    </form>
  </div>
{:else if state === "gone"}
  <div class="center">
    <div class="lock">
      <span class="brand">tankobon</span>
      <h1>This link no longer works</h1>
      <p>It has expired or was removed. Ask whoever sent it for a new one.</p>
    </div>
  </div>
{:else if state === "error"}
  <div class="center">
    <div class="lock">
      <span class="brand">tankobon</span>
      <h1>This did not load</h1>
      <p>{error}</p>
      <button class="btn" onclick={() => { state = "loading"; load(); }}>Try again</button>
    </div>
  </div>
{:else if series}
  <div class="layout">
    <div class="info">
      <section class="hero">
        <img class="backdrop" src={coverUrl(series.id, 400)} alt="" aria-hidden="true" />
        <div class="head">
          <img class="cover" src={coverUrl(series.id, 160)} alt="" />
          <div class="facts">
            <span class="label shared">Shared with you</span>
            <h1>{series.title}</h1>
            {#if series.author || series.artist}
              <div class="who">{[series.author, series.artist].filter((v, i, a) => v && a.indexOf(v) === i).join(" · ")}</div>
            {/if}
            {#if series.status !== "unknown"}<div class="label status">{series.status}</div>{/if}
          </div>
        </div>
      </section>

      <div class="actions">
        {#if next}
          <a class="btn primary go" href="{base}/read/{next.id}">
            {next.last_page > 0 || chapters.some((c) => c.read) ? "Continue" : "Start reading"} · {next.number != null ? `ch. ${chLabel(next)}` : next.name}
          </a>
        {:else if chapters.length}
          <a class="btn go" href="{base}/read/{chapters[0].id}">Read again from the start</a>
        {/if}
        {#if info.download && chapters.length}
          <a class="btn" href={seriesZipUrl()} download><Icon name="download" size={16} />Download all</a>
        {/if}
      </div>

      {#if series.description}
        <p class={["desc", { open: expanded }]}>{plain(series.description)}</p>
        {#if series.description.length > 220}
          <button class="more" onclick={() => (expanded = !expanded)}>{expanded ? "Less" : "More"}</button>
        {/if}
      {/if}
      {#if series.genres.length}
        <ul class="genres">{#each series.genres as g (g)}<li class="label">{g}</li>{/each}</ul>
      {/if}
      {#if info.expires_at}<p class="label expires">Link expires {until(info.expires_at)}</p>{/if}
    </div>

    <div class="list">
      <div class="bar">
        <span class="label">{chapters.length} chapter{chapters.length === 1 ? "" : "s"} · {unread} unread</span>
        <span class="spacer"></span>
        <button class="order" onclick={() => (newestFirst = !newestFirst)} aria-label={newestFirst ? "Newest first; show oldest first" : "Oldest first; show newest first"} title="Order">
          <Icon name="sort" size={16} />{newestFirst ? "Newest first" : "Oldest first"}
        </button>
      </div>
      {#if chapters.length}
        <ul class="chapters">
          {#each shown as c (c.id)}
            <li class={{ read: c.read }}>
              <a class="row" href="{base}/read/{c.id}">
                <span class="text">
                  <span class="name">{title(c)}</span>
                  {#if c.scanlator || c.page_count}<span class="mono sub">{[c.scanlator, c.page_count ? `${c.page_count} pages` : ""].filter(Boolean).join(" · ")}</span>{/if}
                </span>
                <span class="label st">{c.read ? "READ" : c.last_page > 0 ? `PAGE ${c.last_page + 1}` : ""}</span>
              </a>
              {#if info.download}
                <a class="dl" href={chapterFileUrl(c.id)} download aria-label="Download {title(c)}" title="Download (CBZ)"><Icon name="download" size={18} /></a>
              {/if}
            </li>
          {/each}
        </ul>
      {:else}
        <div class="empty"><h2>No chapters yet</h2><p>Nothing of this series is shared yet. Try again later.</p></div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .center {
    min-height: 100dvh;
    display: grid;
    place-items: center;
    padding: 24px;
    background: var(--panel);
  }
  .lock {
    width: min(360px, 100%);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .lock h1 {
    margin: 8px 0 0;
    font-size: 22px;
    font-weight: 600;
    color: var(--ink);
  }
  .lock p {
    margin: 0;
    color: var(--muted);
    font-size: 14px;
  }
  .brand {
    font-family: var(--mono, "IBM Plex Mono", monospace);
    font-size: 12px;
    letter-spacing: 0.08em;
    color: var(--faint);
  }
  .pw {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 8px;
  }
  .pw input {
    font: inherit;
    font-size: 15px;
    padding: 10px 12px;
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    background: var(--panel);
    color: var(--ink);
  }
  .pw input:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .wrong {
    color: var(--bad) !important;
  }
  .lock .btn {
    align-self: flex-start;
  }
  .layout {
    background: var(--panel);
    min-height: 100dvh;
  }
  @media (min-width: 1100px) {
    .layout {
      display: grid;
      grid-template-columns: minmax(340px, 420px) 1fr;
      align-items: start;
    }
    .info {
      position: sticky;
      top: 0;
      min-height: 100dvh;
      max-height: 100dvh;
      overflow-y: auto;
      border-right: 1px solid var(--rule);
      padding-bottom: 24px;
    }
    .info .hero {
      padding-top: 72px;
    }
    .info .go {
      flex: 1 1 100%;
      min-width: 0;
    }
  }
  .hero {
    position: relative;
    overflow: hidden;
    border-bottom: 1px solid var(--rule);
    padding: 48px 28px 24px;
  }
  .backdrop {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    filter: blur(28px) saturate(1.1);
    opacity: 0.35;
    transform: scale(1.2);
  }
  .hero::after {
    content: "";
    position: absolute;
    inset: 40% 0 0 0;
    background: linear-gradient(transparent, var(--panel));
  }
  .head {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: flex-end;
    gap: 20px;
  }
  .cover {
    width: 120px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border-radius: var(--radius-cover);
    box-shadow: var(--cover-shadow);
    background: var(--hover);
    flex-shrink: 0;
  }
  .facts {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .shared {
    color: var(--accent);
  }
  h1 {
    margin: 0;
    font-size: 26px;
    line-height: 1.15;
    font-weight: 600;
    color: var(--ink);
  }
  .who {
    color: var(--muted);
    font-size: 14px;
  }
  .status {
    color: var(--ok);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    padding: 14px 28px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .go {
    min-width: 240px;
  }
  .desc {
    margin: 0;
    padding: 14px 28px 0;
    max-width: 80ch;
    color: var(--muted);
    font-size: 14px;
    white-space: pre-line;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .desc.open {
    display: block;
  }
  .more {
    margin: 4px 28px 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font-size: 13px;
    cursor: pointer;
  }
  .genres {
    list-style: none;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 12px 0 0;
    padding: 0 28px;
  }
  .genres li {
    border: 1px solid var(--rule-soft);
    border-radius: 3px;
    padding: 4px 7px;
  }
  .expires {
    margin: 14px 28px 0;
    color: var(--faint);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 16px 20px 8px 28px;
    border-bottom: 1px solid var(--rule);
    margin-top: 12px;
  }
  .spacer {
    flex: 1;
  }
  .order {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    border: 0;
    border-radius: var(--radius);
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }
  .order:hover {
    background: var(--hover);
    color: var(--ink);
  }
  .chapters {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .chapters li {
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--rule-soft);
  }
  .row {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 11px 28px;
    text-decoration: none;
  }
  .row:hover {
    background: var(--hover);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .name {
    font-size: 14px;
    color: var(--ink);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    font-size: 11px;
    line-height: 1.6;
    color: var(--faint);
  }
  li.read .name,
  .st {
    color: var(--faint);
  }
  .dl {
    flex-shrink: 0;
    width: 40px;
    height: 40px;
    margin-right: 16px;
    display: grid;
    place-items: center;
    border-radius: var(--radius);
    color: var(--faint);
  }
  .dl:hover {
    background: var(--hover);
    color: var(--ink);
  }
  @media (max-width: 640px) {
    .hero {
      padding: 32px 20px 20px;
    }
    .actions,
    .desc,
    .genres {
      padding-left: 20px;
      padding-right: 20px;
    }
    .more,
    .expires {
      margin-left: 20px;
    }
    .row {
      padding: 11px 20px;
    }
    .go {
      flex: 1 1 100%;
      min-width: 0;
    }
    h1 {
      font-size: 22px;
    }
    .cover {
      width: 96px;
    }
  }
</style>
