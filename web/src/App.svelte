<script>
  // The shell: Mihon's five places. A sidebar on wide screens, a bottom bar on phones; the reader is full screen.
  import { route, linkClick } from "./lib/router.svelte.js";
  import Icon from "./lib/Icon.svelte";
  import Library from "./views/Library.svelte";
  import Series from "./views/Series.svelte";
  import Reader from "./views/Reader.svelte";
  import Feed from "./views/Feed.svelte";
  import Browse from "./views/Browse.svelte";
  import Source from "./views/Source.svelte";
  import GlobalSearch from "./views/GlobalSearch.svelte";
  import RemoteSeries from "./views/RemoteSeries.svelte";
  import More from "./views/More.svelte";
  import Categories from "./views/Categories.svelte";
  import Downloads from "./views/Downloads.svelte";
  import UpdateSettings from "./views/UpdateSettings.svelte";
  import Shares from "./views/Shares.svelte";
  import Prepare from "./views/Prepare.svelte";
  import PrepareReview from "./views/PrepareReview.svelte";
  import Guest from "./views/Guest.svelte";
  import { incognito } from "./lib/api.js";
  import { guest, viewer } from "./lib/base.js";
  import { updates, watch as watchUpdates } from "./lib/updates.svelte.js";

  const everywhere = [
    { name: "library", label: "Library", href: "/library" },
    { name: "updates", label: "Updates", href: "/updates" },
    { name: "history", label: "History", href: "/history" },
    { name: "browse", label: "Browse", href: "/browse" },
    { name: "more", label: "More", href: "/more" },
  ];
  // An account that only reads gets the pages it can use.
  const readable = ["library", "updates", "series", "read", "more"];
  const places = everywhere.filter((p) => !viewer.readonly || readable.includes(p.name));

  const r = $derived(route.current);
  let hidden = $state(incognito());
  // Updates' badge and an update's progress are followed for as long as the app is open.
  $effect(() => (guest || viewer.readonly ? undefined : watchUpdates()));
  /** The badge on a place: new chapters not yet seen in Updates. @param {string} name */
  const badge = (name) => (name === "updates" && updates.unseen > 0 ? (updates.unseen > 99 ? "99+" : String(updates.unseen)) : "");
  // A series page belongs to the Library place.
  const place = $derived(
    r.name === "series" ? "library" : r.name === "categories" || r.name === "downloads" || r.name === "update-settings" || r.name === "shares" || r.name.startsWith("prepare") ? "more" : r.name === "source" || r.name === "remote" || r.name === "global" ? "browse" : r.name,
  );
</script>

<svelte:document onclick={linkClick} />
<svelte:window ontankobon-incognito={() => (hidden = incognito())} />

{#if guest && r.name !== "read"}
  <Guest />
{:else if r.name === "read"}
  {#key r.params.chapter}
    <Reader chapter={Number(r.params.chapter)} start={r.query.get("page")} />
  {/key}
{:else}
  <div class="shell">
    <nav class="side" aria-label="Places">
      <a class="brand" href="/library"><span class="mark"><Icon name="library" size={16} /></span>tankobon</a>
      {#each places as p (p.name)}
        <a href={p.href} class={{ on: place === p.name }} aria-current={place === p.name ? "page" : undefined}>
          <Icon name={p.name} />{p.label}
          {#if badge(p.name)}<span class="badge mono" aria-label="{badge(p.name)} new">{badge(p.name)}</span>{/if}
        </a>
      {/each}
    </nav>
    <main>
      {#if hidden}<a class="incognito label" href="/more">Incognito · History is paused</a>{/if}
      {#if viewer.readonly && !readable.includes(r.name)}
        <div class="empty"><h2>Not for this account</h2><p>It can read the library, not change it. <a href="/library">Back to the library</a></p></div>
      {:else if r.name === "library"}
        <Library />
      {:else if r.name === "series"}
        {#key r.params.id}<Series id={Number(r.params.id)} />{/key}
      {:else if r.name === "updates"}
        <Feed kind="updates" />
      {:else if r.name === "history"}
        <Feed kind="history" />
      {:else if r.name === "browse"}
        <Browse />
      {:else if r.name === "global"}
        {#key r.query.get("q")}<GlobalSearch />{/key}
      {:else if r.name === "source"}
        {#key r.params.id}<Source id={r.params.id} />{/key}
      {:else if r.name === "remote"}
        {#key r.params.id + r.query.get("url")}<RemoteSeries id={r.params.id} />{/key}
      {:else if r.name === "more"}
        <More />
      {:else if r.name === "categories"}
        <Categories />
      {:else if r.name === "downloads"}
        <Downloads />
      {:else if r.name === "update-settings"}
        <UpdateSettings />
      {:else if r.name === "shares"}
        <Shares />
      {:else if r.name === "prepare"}
        {#key r.query.get("path")}<Prepare path={r.query.get("path") ?? ""} />{/key}
      {:else if r.name === "prepare-review"}
        {#key r.query.get("path")}<PrepareReview path={r.query.get("path") ?? ""} />{/key}
      {:else}
        <div class="empty"><h2>Nothing here</h2><p><a href="/library">Back to the library</a></p></div>
      {/if}
    </main>
    <nav class="bottom" aria-label="Places">
      {#each places as p (p.name)}
        <a href={p.href} class={{ on: place === p.name }} aria-current={place === p.name ? "page" : undefined}>
          <span class="ico"><Icon name={p.name} size={20} />{#if badge(p.name)}<span class="badge mono" aria-label="{badge(p.name)} new">{badge(p.name)}</span>{/if}</span><span>{p.label}</span>
        </a>
      {/each}
    </nav>
  </div>
{/if}

<style>
  /* Mihon's incognito banner: a thin strip over every page while History is paused. */
  .incognito {
    display: block;
    padding: 5px 28px;
    background: var(--ink);
    color: var(--panel);
    text-decoration: none;
    text-align: center;
  }
  .shell {
    min-height: 100dvh;
    display: flex;
  }
  main {
    flex: 1;
    min-width: 0;
    background: var(--panel);
    display: flow-root;
  }
  .side {
    position: sticky;
    top: 0;
    height: 100dvh;
    width: 208px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 20px 0;
    background: var(--nav);
    border-right: 1px solid var(--rule);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 20px 20px;
    font-weight: 600;
    font-size: 17px;
    letter-spacing: -0.01em;
    color: var(--ink);
    text-decoration: none;
  }
  .mark {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 7px;
    background: var(--accent);
    color: var(--accent-ink);
  }
  .side a:not(.brand) {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 20px;
    font-size: 14px;
    color: var(--muted);
    text-decoration: none;
    border-left: 2px solid transparent;
  }
  .side a:not(.brand):hover {
    background: var(--hover);
    color: var(--ink);
  }
  .side a.on {
    color: var(--ink);
    background: var(--hover);
    border-left-color: var(--accent);
    font-weight: 500;
  }
  .badge {
    margin-left: auto;
    min-width: 20px;
    padding: 1px 6px;
    border-radius: 10px;
    background: var(--accent);
    color: var(--accent-ink);
    font-size: 11px;
    line-height: 16px;
    text-align: center;
  }
  .ico {
    position: relative;
    display: inline-flex;
  }
  .ico .badge {
    position: absolute;
    top: -5px;
    left: 13px;
    min-width: 16px;
    padding: 0 4px;
    font-size: 10px;
    line-height: 15px;
  }
  .bottom {
    display: none;
  }
  @media (max-width: 760px) {
    .side {
      display: none;
    }
    main {
      padding-bottom: calc(64px + env(safe-area-inset-bottom));
    }
    .bottom {
      display: flex;
      position: fixed;
      inset: auto 0 0 0;
      z-index: 10;
      background: var(--nav);
      border-top: 1px solid var(--rule);
      box-sizing: border-box;
      height: calc(64px + env(safe-area-inset-bottom)); /* what main and the sticky bars leave free */
      padding-bottom: env(safe-area-inset-bottom);
    }
    .bottom a {
      flex: 1;
      display: flex;
      flex-direction: column;
      align-items: center;
      justify-content: center;
      gap: 3px;
      font-size: 11px;
      color: var(--faint);
      text-decoration: none;
    }
    .bottom a.on {
      color: var(--accent);
    }
  }
</style>
