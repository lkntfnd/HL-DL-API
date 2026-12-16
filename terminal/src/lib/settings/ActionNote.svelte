<script lang="ts">
  import type { ActionState } from './notify.svelte';

  let { state, id }: { state: ActionState; id?: string } = $props();
</script>

<p class="note" {id} role="status" data-phase={state.phase}>
  {#if state.phase === 'busy'}
    {state.what}...
  {:else if state.phase === 'done' || state.phase === 'ask'}
    {state.message}
  {:else if state.phase === 'failed'}
    <strong>Failed.</strong> {state.message}
  {/if}
</p>

<style>
  .note {
    min-height: calc(var(--fs-2) * var(--lh));
    color: var(--text-2);
    font-size: var(--fs-2);
  }
  .note[data-phase='done'] {
    color: var(--amber);
  }
  .note[data-phase='failed'] {
    color: var(--text);
    text-decoration: underline;
    text-decoration-color: var(--amber);
    text-underline-offset: 3px;
  }
</style>
