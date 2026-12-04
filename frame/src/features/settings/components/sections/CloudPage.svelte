<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import { cloudPreview, type CloudMeter } from "../../lib/cloud";
  import * as state from "../../lib/settings-state.svelte";

  let { preview = cloudPreview() }: { preview?: ReturnType<typeof cloudPreview> } = $props();

  const gets = [
    { title: m.cloud_get_agents, detail: m.cloud_get_agents_detail },
    { title: m.cloud_get_voice, detail: m.cloud_get_voice_detail },
    { title: m.cloud_get_pool, detail: m.cloud_get_pool_detail },
  ];
  const meterName = (meter: CloudMeter) =>
    meter.id === "runner" ? m.cloud_meter_runner() : m.cloud_meter_voice();
  const meterFigure = (meter: CloudMeter) =>
    meter.id === "runner"
      ? m.cloud_meter_hours({ used: String(meter.used), included: String(meter.included) })
      : m.cloud_meter_minutes({ used: String(meter.used), included: String(meter.included) });
</script>

<SettingsGroup title={m.cloud_plan_title()} description={m.cloud_plan_account_note()}>
  <SettingsRow
    title={preview.plan === "pro" ? m.cloud_plan_pro() : m.cloud_plan_free()}
    description={preview.plan === "pro" ? m.cloud_plan_pro_detail() : m.cloud_plan_free_detail()}
    settingId="cloud.plan"
  >
    <Button size="compact" variant="secondary" onclick={() => state.select("account")}
      >{m.cloud_plan_account()}</Button
    >
  </SettingsRow>
</SettingsGroup>

<SettingsGroup title={m.cloud_gets_title()}>
  <ul class="gets" role="list">
    {#each gets as get, index (index)}
      <li>
        <h3>{get.title()}</h3>
        <p>{get.detail()}</p>
      </li>
    {/each}
  </ul>
</SettingsGroup>

<SettingsGroup
  title={m.cloud_usage_title()}
  description={preview.example ? m.cloud_usage_preview() : m.cloud_usage_note()}
>
  {#if preview.meters.length}
    <div class="meters" data-example={preview.example || undefined}>
      {#each preview.meters as meter (meter.id)}
        <div class="meter">
          <div class="meter-head">
            <span>{meterName(meter)}</span>
            <span class="figure"
              >{#if preview.example}<span class="tag">{m.cloud_usage_preview_tag()}</span
                >{/if}{meterFigure(meter)}</span
            >
          </div>
          <progress
            value={meter.used}
            max={meter.included}
            aria-label={`${meterName(meter)}, ${meterFigure(meter)}${preview.example ? `, ${m.cloud_usage_preview_tag()}` : ""}`}
          ></progress>
        </div>
      {/each}
    </div>
  {:else}
    <p class="empty">{m.cloud_usage_none()}</p>
  {/if}
</SettingsGroup>

<SettingsGroup title={m.cloud_runners_title()} description={m.cloud_runners_note()}>
  {#if preview.runners.length}
    {#each preview.runners as runner (runner.id)}
      <SettingsRow title={runner.name}
        ><span class="figure">{m.cloud_runner_ready()}</span></SettingsRow
      >
    {/each}
  {:else}
    <p class="empty" role="status">{m.cloud_runners_none()}</p>
  {/if}
</SettingsGroup>

<style>
  .gets {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .gets li {
    padding: 13px 16px;
  }

  .gets li + li {
    border-block-start: 0.5px solid var(--color-border);
  }

  .gets h3 {
    margin: 0;
    font-size: var(--text-body);
    font-weight: 500;
    line-height: 1.35;
  }

  .gets p {
    margin: 3px 0 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.45;
  }

  .meters {
    display: grid;
    gap: 16px;
    padding: 14px 16px 16px;
  }

  .meter {
    display: grid;
    gap: 8px;
  }

  .meter-head {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    font-size: var(--text-body);
  }

  .figure {
    color: var(--color-muted);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
  }

  .tag {
    margin-inline-end: 8px;
    padding: 1px 6px;
    border-radius: var(--radius-capsule);
    background: var(--color-tile);
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 550;
  }

  progress {
    inline-size: 100%;
    block-size: 6px;
    overflow: hidden;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-tile);
    appearance: none;
  }

  progress::-webkit-progress-bar {
    border-radius: var(--radius-capsule);
    background: var(--color-tile);
  }

  progress::-webkit-progress-value {
    border-radius: var(--radius-capsule);
    background: var(--color-text);
  }

  progress::-moz-progress-bar {
    border-radius: var(--radius-capsule);
    background: var(--color-text);
  }

  /* Example figures read quieter than real ones would. */
  [data-example] progress::-webkit-progress-value {
    background: var(--color-faint);
  }

  .empty {
    margin: 0;
    padding: 14px 16px;
    color: var(--color-muted);
    font-size: var(--text-body);
  }
</style>
