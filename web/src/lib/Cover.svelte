<script>
  // A series' cover: fades in when it arrives; when there is none, a plain book cover with the title on it.
  /** @type {{ src: string, title: string, lazy?: boolean, small?: boolean }} */
  let { src, title, lazy = true, small = false } = $props();
  let loaded = $state(false);
  let failed = $state(false);
  /** One the browser has already does not fade in again. @param {HTMLImageElement} el */
  const ready = (el) => {
    if (el.complete && el.naturalWidth) loaded = true;
  };
</script>

{#if failed}
  <span class={["none", { small }]} aria-hidden="true">{small ? title.slice(0, 1) : title}</span>
{:else}
  <img {@attach ready} class={{ loaded }} {src} alt="" loading={lazy ? "lazy" : "eager"} decoding="async" onload={() => (loaded = true)} onerror={() => (failed = true)} />
{/if}

<style>
  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0;
    transition:
      opacity 0.18s,
      transform 0.2s;
  }
  img.loaded {
    opacity: 1;
  }
  .none {
    display: flex;
    align-items: flex-end;
    width: 100%;
    height: 100%;
    padding: 12px 10px 14px 16px;
    overflow: hidden;
    font-size: 14px;
    font-weight: 600;
    line-height: 1.2;
    color: var(--muted);
    background: linear-gradient(90deg, var(--rule-soft) 6px, var(--hover) 6px);
  }
  .none.small {
    align-items: center;
    justify-content: center;
    padding: 0;
    background: var(--hover);
  }
</style>
