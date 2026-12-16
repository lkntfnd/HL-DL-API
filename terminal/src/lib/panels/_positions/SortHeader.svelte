<script lang="ts">
  import Icon from '../../ui/Icon.svelte';

  interface Props {
    label: string;
    title?: string | undefined;
    numeric?: boolean;
    sort: 'ascending' | 'descending' | 'none';
    onsort: () => void;
    drop?: number | undefined;
  }

  let { label, title, numeric = false, sort, onsort, drop }: Props = $props();
</script>

<th scope="col" class="sortable" class:num={numeric} aria-sort={sort} data-drop={drop}>
  <button type="button" {title} onclick={onsort}>
    {#if sort !== 'none'}
      <Icon name={sort === 'ascending' ? 'sort-asc' : 'sort-desc'} />
    {/if}
    <span>{label}</span>
  </button>
</th>
