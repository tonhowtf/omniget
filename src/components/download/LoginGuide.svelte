<script lang="ts">
  import { t } from "$lib/i18n";
  import { settingsHref } from "$lib/settings-navigation";
  import { GUIDE_SITE_NAMES, type GuideSite } from "$lib/home/login-guide";

  let { site, onBrowser }: { site: GuideSite; onBrowser: () => void } = $props();

  const extensionHref = settingsHref("integrations", "extension");
  let name = $derived(GUIDE_SITE_NAMES[site]);
</script>

<section class="login-guide" aria-label={$t("login_guide.title", { site: name }) as string}>
  <p class="login-guide-title">{$t("login_guide.title", { site: name })}</p>
  <div class="login-guide-way">
    <p>{$t("login_guide.in_app", { site: name })}</p>
    <button type="button" class="btn btn-primary btn-sm" onclick={onBrowser}>{$t("omnibox.try_builtin_browser")}</button>
  </div>
  <details>
    <summary>{$t("login_guide.cookies")}</summary>
    <ol>
      <li>{$t("login_guide.step_sign_in", { site: name })}</li>
      <li>{$t("login_guide.step_save")} <a href={extensionHref}>{$t("login_guide.get_extension")}</a></li>
      <li>{$t("login_guide.step_check", { site: name })} <a href="/settings?tab=cookies">{$t("settings.downloads.cookies.title")}</a></li>
      <li>{$t("login_guide.step_retry")}</li>
    </ol>
  </details>
  <p class="login-guide-tip">{$t(`login_guide.tip_${site}`)}</p>
</section>

<style>
  .login-guide {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    font-size: var(--text-sm);
    color: var(--text);
    text-align: start;
  }

  .login-guide p,
  .login-guide ol {
    margin: 0;
  }

  .login-guide-title {
    font-weight: 600;
  }

  .login-guide-way {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .login-guide a {
    color: var(--accent-text);
    text-decoration: underline;
  }

  .login-guide .btn {
    max-width: 100%;
    height: auto;
    min-height: 32px;
    padding-block: var(--space-1);
    white-space: normal;
  }

  .login-guide summary {
    cursor: pointer;
  }

  .login-guide ol {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding-block-start: var(--space-2);
    padding-inline-start: var(--space-5);
  }

  .login-guide-tip {
    color: var(--text-muted);
  }
</style>
