<script>
  // More › Shared links: every guest link, to see who can read what and to remove links.
  import PageHead from "../lib/PageHead.svelte";
  import Icon from "../lib/Icon.svelte";
  import ShareList from "../lib/ShareList.svelte";
</script>

<PageHead title="Shared links" back="/more" backLabel="Back to More" />
<div class="wrap">
  <p class="intro">Each link opens one series to anyone who has it, without an account: reading, and downloading when you allow it. Removing a link closes it at once.</p>
  <ShareList />
</div>

<style>
  .wrap {
    max-width: 720px;
  }
  .intro {
    margin: 0;
    padding: 18px 28px;
    font-size: 14px;
    color: var(--muted);
    border-bottom: 1px solid var(--rule-soft);
  }
  @media (max-width: 760px) {
    .intro {
      padding: 14px 16px;
    }
  }
</style>
