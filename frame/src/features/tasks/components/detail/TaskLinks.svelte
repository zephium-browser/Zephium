<script lang="ts">
  import { commands } from "$shared/ipc/bindings";
  import type { TaskDetail_Serialize } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import {
    Cancel01Icon,
    File01Icon,
    GitPullRequestIcon,
    GithubIcon,
    Globe02Icon,
    Layers01Icon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { isComposing } from "$shared/lib/keyboard";

  type Detail = Pick<TaskDetail_Serialize, "links" | "github" | "desks" | "context">;
  let {
    detail,
    focus = false,
    onlink,
    onunlink,
  }: {
    detail: Detail;
    /** The add field takes focus when it opens, as L asks. */
    focus?: boolean;
    onlink: (url: string) => Promise<string | null>;
    onunlink: (link: string) => Promise<string | null>;
  } = $props();

  let adding = $state(false);
  let url = $state("");
  let failure = $state<string | null>(null);
  let busy = $state(false);

  $effect(() => {
    if (focus) adding = true;
  });

  const STATE = {
    open: m.tasks_github_open,
    closed: m.tasks_github_closed,
    merged: m.tasks_github_merged,
  };
  const open = (href: string) => {
    if (/^https?:\/\//iu.test(href)) void commands.browserOpenUrl(href, true);
  };

  async function add() {
    const value = url.trim();
    if (!value || busy) return;
    busy = true;
    failure = await onlink(value.slice(0, 2048));
    busy = false;
    if (failure === null) {
      url = "";
      adding = false;
    }
  }

  async function remove(id: string) {
    failure = await onunlink(id);
  }
</script>

<section class="links" aria-label={m.tasks_links()}>
  <div class="head">
    <h3>{m.tasks_links()}</h3>
    <button type="button" class="add" onclick={() => (adding = !adding)}
      >{m.tasks_add_link()}</button
    >
  </div>
  {#if detail.context}<button type="button" class="link" onclick={() => open(detail.context!.url)}
      ><Icon icon={Globe02Icon} size={14} /><span
        >{m.tasks_from_page({ title: detail.context.title })}</span
      ></button
    >{/if}
  {#each detail.github as item (item.id)}<button
      type="button"
      class="link github"
      onclick={() =>
        open(
          `https://github.com/${item.item.owner}/${item.item.repo}/${item.item.kind === "pull" ? "pull" : "issues"}/${item.item.number}`,
        )}
      ><Icon icon={item.item.kind === "pull" ? GitPullRequestIcon : GithubIcon} size={14} /><span
        >{item.title}</span
      ><small data-state={item.state}
        >{item.error ? m.tasks_not_synced() : item.state ? STATE[item.state]() : ""}</small
      ></button
    >{/each}
  {#each detail.links.filter((link) => link.kind !== "github") as link (link.id)}<div class="row">
      {#if link.kind === "page"}<button type="button" class="link" onclick={() => open(link.target)}
          ><Icon icon={Globe02Icon} size={14} /><span>{link.title || link.target}</span></button
        >{:else}<span class="link static"
          ><Icon icon={File01Icon} size={14} /><span>{link.title || link.target}</span></span
        >{/if}
      <button
        type="button"
        class="remove"
        aria-label={m.tasks_remove_link({ title: link.title || link.target })}
        onclick={() => void remove(link.id)}><Icon icon={Cancel01Icon} size={11} /></button
      >
    </div>{/each}
  {#each detail.desks as desk (desk.id)}<span class="link static"
      ><Icon icon={Layers01Icon} size={14} /><span>{desk.title}</span></span
    >{/each}
  {#if adding}<input
      class="field"
      type="url"
      aria-label={m.tasks_add_link()}
      placeholder={m.tasks_link_placeholder()}
      readonly={busy}
      bind:value={url}
      {@attach (node) => node.focus()}
      onkeydown={(event) => {
        if (isComposing(event)) return;
        if (event.key === "Enter") {
          event.preventDefault();
          void add();
        } else if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          adding = false;
          url = "";
        }
      }}
    />{/if}
  {#if failure}<p class="failure" role="alert">{failure}</p>{/if}
</section>

<style>
  .links {
    display: grid;
    gap: 2px;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  h3 {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 550;
  }

  .add {
    padding: 2px 6px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .add:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .row {
    display: flex;
    align-items: center;
  }

  .link {
    display: flex;
    align-items: center;
    flex: 1;
    gap: 8px;
    min-inline-size: 0;
    block-size: 28px;
    margin-inline: -6px;
    padding: 0 6px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    text-align: start;
    cursor: default;
  }

  button.link:hover {
    background: var(--color-fill-hover);
  }

  .link :global(svg) {
    flex: none;
    color: var(--color-muted);
  }

  .link span {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  small {
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  small[data-state="open"] {
    color: var(--color-success);
  }

  small[data-state="merged"] {
    color: var(--color-info);
  }

  .remove {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 22px;
    block-size: 22px;
    margin-inline-start: 8px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-faint);
    opacity: 0;
    cursor: default;
  }

  .field {
    block-size: 28px;
    margin-block-start: 4px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-field);
    background: var(--color-field);
    box-shadow: var(--shadow-field);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    outline: none;
  }

  .field:focus {
    box-shadow: var(--shadow-field-focus);
  }

  .remove:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .add:focus-visible,
  .link:focus-visible,
  .remove:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
    opacity: 1;
  }

  .row:hover .remove {
    opacity: 1;
  }

  .failure {
    margin: 0;
    color: var(--color-danger);
    font-size: var(--text-label);
  }
</style>
