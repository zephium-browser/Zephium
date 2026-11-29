<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import type { WorkCliRowV1 } from "$shared/ipc/bindings";
  import { GithubSession } from "$domain/github";
  import { loadGithubConnect } from "$features/areas";
  import SettingsGroup from "$shared/ui/SettingsGroup";

  /** Settings › Connections › GitHub: the profile's sign-in, with the CLI's state when known. */
  let { profile, cli }: { profile: string; cli: WorkCliRowV1 | null } = $props();

  let session = $state.raw<GithubSession | null>(null);
  $effect(() => {
    const owner = new GithubSession(profile);
    session = owner;
    void owner.start();
    return () => {
      owner.dispose();
      if (session === owner) session = null;
    };
  });
</script>

<SettingsGroup title={m.github_title()} description={m.github_about()}>
  {#if session}{#await loadGithubConnect() then { default: GithubConnect }}<GithubConnect
        {session}
        cli={cli?.status ?? null}
      />{/await}{/if}
</SettingsGroup>
