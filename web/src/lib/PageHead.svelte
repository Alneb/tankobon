<script>
  // The top of every page: its name, the way back, its tools and (Library, Browse) its tabs. It stays in view while
  // the page scrolls, and names the browser's tab.
  import Icon from "./Icon.svelte";
  /** @type {{ title: string, sub?: string, back?: string, backLabel?: string, children?: import("svelte").Snippet, tabs?: import("svelte").Snippet }} */
  let { title, sub = "", back, backLabel = "Back", children, tabs } = $props();
</script>

<svelte:head><title>{title} · tankobon</title></svelte:head>

<div class="phead">
  <header>
    {#if back}<a class="btn icon ghost" href={back} aria-label={backLabel} title={backLabel}><Icon name="back" /></a>{/if}
    <h1>{title}</h1>
    {#if sub}<span class="label sub">{sub}</span>{/if}
    <div class="tools">{@render children?.()}</div>
  </header>
  {@render tabs?.()}
</div>

<style>
  .phead {
    position: sticky;
    top: 0;
    z-index: 5;
    background: var(--panel);
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 14px;
    min-height: 68px;
    padding: 12px 28px;
    border-bottom: 1px solid var(--rule);
  }
  .ghost {
    margin: 0 -4px 0 -12px;
  }
  h1 {
    margin: 0;
    min-width: 0;
    font-size: 22px;
    line-height: 1.2;
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--ink);
    overflow-wrap: anywhere;
  }
  .tools {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }
  .tools:empty {
    display: none;
  }
  @media (max-width: 760px) {
    header {
      min-height: 56px;
      padding: 8px 12px 8px 16px;
      gap: 6px 10px;
    }
    .ghost {
      margin-left: -8px;
    }
    h1 {
      margin-right: auto;
      font-size: 20px;
    }
    /* The tools join the title's row, so a wide one (an open search) can take the next row whole. */
    .tools {
      display: contents;
    }
    .sub {
      display: none;
    }
  }
</style>
