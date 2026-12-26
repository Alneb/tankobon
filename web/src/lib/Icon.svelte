<script>
  /** Line icons, drawn on a 24-unit grid with the current text colour. */
  /** @type {{ name: string, size?: number }} */
  let { name, size = 18 } = $props();
  /** @type {Record<string, string>} */
  const paths = {
    library: "M4 4h4v16H4zM10 4h4v16h-4zM16.5 4.5l3.5 1-4 15-3.5-1z",
    updates: "M12 3v4M12 17v4M3 12h4M17 12h4M5.6 5.6l2.8 2.8M15.6 15.6l2.8 2.8M5.6 18.4l2.8-2.8M15.6 8.4l2.8-2.8",
    history: "M3 12a9 9 0 1 0 3-6.7M3 4v5h5M12 7v5l3 3",
    browse: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c2.5 3 2.5 15 0 18M12 3c-2.5 3-2.5 15 0 18",
    more: "M5 12h.01M12 12h.01M19 12h.01",
    search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-3.5-3.5",
    back: "M15 18 9 12l6-6",
    next: "m9 18 6-6-6-6",
    grid: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
    list: "M4 6h16M4 12h16M4 18h16",
    share: "M10 14a4 4 0 0 0 5.7 0l3.6-3.6a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3.6 3.6a4 4 0 0 0 5.7 5.7l1-1",
    copy: "M9 9h11v11H9zM5 15H4V4h11v1",
    lock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
    trash: "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3",
    sort: "M7 4v16M3 16l4 4 4-4M17 20V4M13 8l4-4 4 4",
    check: "M5 12l5 5L20 7",
    bookmark: "M6 3h12v18l-6-4-6 4z",
    refresh: "M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7",
    close: "M6 6l12 12M18 6 6 18",
    settings: "M4 7h10M18 7h2M4 17h4M12 17h8M14 4v6M8 14v6",
    select: "M4 4h16v16H4zM8 12l3 3 5-6",
    up: "m6 15 6-6 6 6",
    expand: "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5",
    shrink: "M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5",
    book: "M12 6c-2-1.5-5-2-8-2v14c3 0 6 .5 8 2 2-1.5 5-2 8-2V4c-3 0-6 .5-8 2zM12 6v14",
    strip: "M7 3h10v6H7zM7 9h10v6H7zM7 15h10v6H7z",
    fit: "M4 4h16v16H4zM9 9h6v6H9z",
    bookmarked: "M6 3h12v18l-6-4-6 4z",
    play: "M8 5.5v13l10.5-6.5z",
    pause: "M8 5v14M16 5v14",
    download: "M12 4v11M7 10l5 5 5-5M5 20h14",
    downloaded: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM8 12l3 3 5-6",
    trash: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13",
    top: "M5 4h14M12 20V8M7 13l5-5 5 5",
    bottom: "M5 20h14M12 4v12M7 11l5 5 5-5",
    down: "m6 9 6 6 6-6",
    filter: "M3 5h18l-7 8v6l-4 2v-8z",
    tag: "M3 12V3h9l9 9-9 9zM7.5 7.5h.01",
    migrate: "M4 8h14m-4-4 4 4-4 4M20 16H6m4-4-4 4 4 4",
    scissors: "M6 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM20 4 8.1 15.9M14.5 14.5 20 20M8.1 8.1 12 12",
    folder: "M3 6h6l2 2h10v11H3z",
    shuffle: "M16 3h5v5M4 20 21 3M21 16v5h-5M15 15l6 6M4 4l5 5",
  };
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d={paths[name] ?? ""} />
</svg>
