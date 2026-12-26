<script>
  // A panel over the page: from the right on wide screens, from the bottom on phones. Escape, the close button and
  // a click outside close it. Built on <dialog>, so focus stays inside while it is open.
  /** @type {{ open: boolean, title: string, children: import("svelte").Snippet, footer?: import("svelte").Snippet, onclose?: () => void }} */
  let { open = $bindable(), title, children, footer, onclose } = $props();
  /** @type {HTMLDialogElement|undefined} */
  let dlg = $state();

  $effect(() => {
    if (!dlg) return;
    if (open && !dlg.open) dlg.showModal();
    else if (!open && dlg.open) dlg.close();
  });

  function closed() {
    open = false;
    onclose?.();
  }
  /** @param {MouseEvent} e */
  function outside(e) {
    if (e.target === dlg) dlg?.close();
  }
</script>

<dialog class="sheet" bind:this={dlg} onclose={closed} onclick={outside} aria-label={title}>
  <div class="inner">
    <header>
      <h2>{title}</h2>
      <button class="btn icon" onclick={() => dlg?.close()} aria-label="Close"><svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg></button>
    </header>
    <div class="body">{@render children()}</div>
    {#if footer}<footer>{@render footer()}</footer>{/if}
  </div>
</dialog>

<style>
  dialog {
    margin: 0 0 0 auto;
    padding: 0;
    height: 100dvh;
    max-height: 100dvh;
    width: min(400px, 100vw);
    border: 0;
    border-left: 1px solid var(--rule);
    background: var(--panel);
    color: var(--text);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.35);
  }
  .inner {
    display: flex;
    flex-direction: column;
    height: 100%;
    max-height: inherit;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 12px 12px 12px 20px;
    border-bottom: 1px solid var(--rule);
  }
  h2 {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
    color: var(--ink);
  }
  header .btn {
    border: 0;
  }
  .body {
    flex: 1;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 12px 20px calc(12px + env(safe-area-inset-bottom));
    border-top: 1px solid var(--rule-soft);
  }
  @media (max-width: 760px) {
    dialog {
      margin: auto 0 0 0;
      width: 100vw;
      max-width: 100vw;
      height: fit-content;
      max-height: 85dvh;
      border: 0;
      border-top: 1px solid var(--rule);
      border-radius: 10px 10px 0 0;
    }
  }
</style>
