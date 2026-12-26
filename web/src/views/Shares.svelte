<script>
  // More › Shared links: every guest link, to see who can read what and to remove links.
  import Icon from "../lib/Icon.svelte";
  import ShareList from "../lib/ShareList.svelte";
</script>

<header>
  <a class="btn icon" href="/more" aria-label="Back to More"><Icon name="back" /></a>
  <h1>Shared links</h1>
</header>
<div class="wrap">
  <p class="intro">Each link opens one series to anyone who has it, without an account: reading, and downloading when you allow it. Removing a link closes it at once.</p>
  <ShareList />
</div>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 28px;
    border-bottom: 1px solid var(--rule);
  }
  h1 {
    margin: 0;
    font-size: 22px;
    font-weight: 600;
    color: var(--ink);
  }
  .wrap {
    max-width: 720px;
  }
  .intro {
    margin: 0;
    padding: 14px 20px;
    font-size: 14px;
    color: var(--muted);
    border-bottom: 1px solid var(--rule-soft);
  }
  @media (max-width: 760px) {
    header {
      padding: 12px 16px;
    }
  }
</style>
