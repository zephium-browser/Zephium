<script lang="ts">
  import FocusView from "../FocusView.svelte";
  import FocusHeader from "../FocusHeader.svelte";
  let {
    bounds,
    onclose,
    kind = "",
    behind = null,
  }: {
    bounds: DOMRect;
    onclose: () => void;
    kind?: string;
    behind?: HTMLElement | null;
  } = $props();
</script>

<FocusView
  {bounds}
  {kind}
  {behind}
  preferred={{ width: 2000, height: 2000 }}
  title="Stripe"
  {onclose}
>
  <FocusHeader kind="Subject" title="Stripe" host="stripe.com" onhost={() => {}} />
  <div style:block-size="2400px"><button type="button">Make tasks</button></div>
</FocusView>
