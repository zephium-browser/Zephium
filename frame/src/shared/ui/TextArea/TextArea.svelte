<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLTextareaAttributes } from "svelte/elements";
  let {
    label,
    labelHidden = false,
    hint,
    error,
    value = $bindable(""),
    action,
    ...rest
  }: Omit<HTMLTextareaAttributes, "value"> & {
    label: string;
    labelHidden?: boolean;
    hint?: string;
    error?: string;
    value?: string;
    /** A control that sits inside the field's trailing bottom corner. */
    action?: Snippet;
  } = $props();
  const uid = $props.id();
</script>

<div class="ui-field">
  <label for={uid} class:sr-only={labelHidden}>{label}</label>
  <div class="ui-area" data-action={action ? true : undefined}>
    <textarea
      rows="3"
      {...rest}
      id={uid}
      bind:value
      class="ui-input"
      aria-invalid={error ? true : undefined}
      aria-describedby={error || hint ? `${uid}-help` : undefined}></textarea>
    {#if action}<div class="ui-area-action">{@render action()}</div>{/if}
  </div>
  {#if error || hint}<p id={`${uid}-help`} class="ui-help" data-error={!!error}>
      {error || hint}
    </p>{/if}
</div>

<style>
  /* A field is fill at rest and fill plus a ring while editing: the ring is
     what says the caret is in here, so it cannot also be the thing that says
     the field exists. */
  .ui-field {
    display: grid;
    gap: 6px;
    min-width: 0;
  }

  label {
    font-size: var(--text-label);
    font-weight: 500;
    color: var(--color-muted);
  }

  .ui-input {
    box-sizing: border-box;
    width: 100%;
    min-width: 0;
    min-height: 88px;
    padding: 8px 14px;
    resize: vertical;
    border: 0;
    border-radius: var(--radius-control);
    background: var(--color-field);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    line-height: 1.5;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      box-shadow var(--motion-instant) var(--ease-smooth);
  }

  .ui-area {
    position: relative;
    min-width: 0;
  }

  .ui-area-action {
    position: absolute;
    inset-block-end: 10px;
    inset-inline-end: 10px;
    display: flex;
    gap: 6px;
  }

  .ui-input::placeholder {
    color: var(--color-faint);
  }

  .ui-input:focus {
    outline: none;
    background: var(--color-field-hover);
    box-shadow: var(--shadow-field-focus);
  }

  .ui-input:disabled {
    opacity: 0.5;
  }

  .ui-input:hover:not(:disabled, :focus) {
    background: var(--color-field-hover);
  }

  .ui-input[aria-invalid="true"] {
    box-shadow: inset 0 0 0 1px var(--color-danger);
  }

  .ui-area[data-action] .ui-input {
    min-height: 0;
    padding: 12px 14px 52px;
    resize: none;
  }

  .ui-help {
    display: block;
    margin: 0;
    font-size: var(--text-label);
    line-height: 1.6;
    color: var(--color-muted);
  }

  .ui-help[data-error="true"] {
    color: var(--color-danger);
  }

  @media (forced-colors: active) {
    .ui-input {
      border: 1px solid ButtonText;
      box-shadow: none;
    }

    .ui-input[aria-invalid="true"] {
      outline: 2px dashed ButtonText;
    }
  }
</style>
