<script lang="ts">
  import { tick } from 'svelte';
  import { stream } from '../../api/stream.svelte';
  import { clock } from '../../data/clock.svelte';
  import { useResource } from '../../data/resource.svelte';
  import { age, utcDateTime } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import { fit } from '../../ui/fit';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import { HeldList, ScrollPin } from '../_feeds/scroll-pin.svelte';
  import Segmented from '../_market/Segmented.svelte';
  import { rowTarget } from '../_positions/table';
  import '../toolbar.css';
  import { CATEGORY_OPTIONS, type NewsSettings } from './def';
  import { filterNews, mergeNews, parseNews, parseNewsItem, type NewsItem } from './news';

  let { panel, symbol, focused }: PanelProps<'NEWS', NewsSettings> = $props();

  const LIVE_CAP = 200;
  const settings = $derived(panel.settings);
  const category = $derived(
    CATEGORY_OPTIONS.some((o) => o.value === settings.category) ? settings.category : 'all',
  );
  let text = $state('');

  // One request for all categories, shared by every NEWS panel; the category filter runs here.
  const feed = useResource(
    () => ({ endpoint: '/api/news', query: { category: 'all' as const, limit: 200 } }),
    {
      everyMs: 30_000,
      parse: parseNews,
    },
  );

  let live = $state.raw<NewsItem[]>([]);
  const serverHasNews = $derived(feed.data !== null);

  // Subscribe only once the endpoint answered: an older server refuses the news topic for the whole stream.
  $effect(() => {
    if (!serverHasNews) return;
    return stream.on('news', (raw) => {
      const item = parseNewsItem(raw);
      if (item) live = mergeNews(live, [item], LIVE_CAP);
    });
  });

  const all = $derived(mergeNews(feed.data ?? [], live));
  const pin = new ScrollPin();
  const held = new HeldList(
    () => all,
    (i) => i.id,
    pin,
  );
  const filter = $derived({ category, text });
  const items = $derived(filterNews(held.shown, filter));
  const fresh = $derived(filterNews(held.fresh, filter).length);

  let activeId = $state<string | null>(null);
  const activeIndex = $derived(
    Math.max(
      0,
      items.findIndex((i) => i.id === activeId),
    ),
  );
  let list = $state<HTMLOListElement>();

  async function moveTo(index: number) {
    const item = items[index];
    if (!item) return;
    activeId = item.id;
    await tick();
    list?.querySelector<HTMLElement>(`a[data-id="${CSS.escape(item.id)}"]`)?.focus();
  }

  function onItemKey(e: KeyboardEvent, index: number) {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const target = rowTarget(e.key, index, items.length);
    if (target === null) return;
    e.preventDefault();
    void moveTo(target);
  }

  const body = $derived.by((): BodyState =>
    resourceState(feed, {
      what: 'the news feeds',
      isEmpty: (d) => d.length === 0 && live.length === 0,
      empty:
        'The server has no headlines yet. It polls its RSS and Atom feeds every few minutes; check HLDL_NEWS and HLDL_NEWS_FEEDS if this stays empty.',
    }),
  );

  const isoTime = (ms: number) => new Date(ms).toISOString();
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={feed.lastUpdated}
  stale={feed.stale}
>
  {#snippet controls()}
    <Segmented
      label="Category"
      value={category}
      options={CATEGORY_OPTIONS}
      onchange={(v) => workspaces.updateSettings(panel.id, { category: v })}
      fit={2}
    />
  {/snippet}
  {#snippet children()}
    <div class="news" {@attach pin.attach}>
      <div class="ptoolbar" {@attach fit}>
        <label>
          <span class="visually-hidden">Filter headlines</span>
          <input
            type="search"
            placeholder="Filter headlines"
            spellcheck="false"
            autocomplete="off"
            bind:value={text}
          />
        </label>
        <span class="count" data-fit="1">{items.length} of {all.length}</span>
      </div>
      {#if fresh > 0}
        <button type="button" class="fresh" onclick={() => held.release()}>
          {fresh} new {fresh === 1 ? 'headline' : 'headlines'}. Show them
        </button>
      {/if}
      {#if items.length === 0}
        <p class="none">
          {text.trim() !== ''
            ? `No headline matches "${text.trim()}".`
            : `No ${category === 'all' ? '' : `${category} `}headlines yet.`}
        </p>
      {:else}
        <ol bind:this={list} aria-label="Headlines, newest first">
          {#each items as item, i (item.id)}
            <li>
              <div class="meta">
                <time datetime={isoTime(item.published)} title="{utcDateTime(item.published)} UTC">
                  {age(item.published, clock.now)}
                </time>
                <span class="source">{item.source}</span>
                <span class="cat">{item.category === 'crypto' ? 'CRYPTO' : 'MARKETS'}</span>
              </div>
              <a
                href={item.url}
                target="_blank"
                rel="noopener noreferrer"
                data-id={item.id}
                tabindex={i === activeIndex ? 0 : -1}
                onkeydown={(e) => onItemKey(e, i)}
                onfocus={() => (activeId = item.id)}
              >
                {item.title}<span class="visually-hidden">, {item.source}, opens in a new tab</span>
              </a>
              {#if item.summary}
                <p class="summary">{item.summary}</p>
              {/if}
            </li>
          {/each}
        </ol>
      {/if}
      <p class="visually-hidden" role="status">
        {fresh > 0 ? `${fresh} new headlines above` : ''}
      </p>
    </div>
  {/snippet}
</PanelFrame>

<style>
  .news {
    min-height: 100%;
  }
  .ptoolbar input {
    width: 22ch;
  }
  .fresh {
    position: sticky;
    top: var(--bar-h);
    z-index: 2;
    display: block;
    width: 100%;
    height: max(var(--row-h), 24px);
    padding: 0 var(--space-4);
    background: var(--amber-wash);
    border: 0;
    border-bottom: 1px solid var(--amber-dim);
    color: var(--amber);
    font-size: var(--fs-2);
    text-align: left;
  }
  .fresh:hover {
    background: var(--amber);
    color: var(--on-amber);
  }
  .fresh:hover:focus-visible {
    outline-color: var(--on-amber);
  }
  .fresh:focus-visible {
    outline-offset: -2px;
  }
  .none {
    padding: var(--space-5);
    color: var(--text-2);
  }
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: grid;
    gap: var(--space-1);
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--rule);
  }
  li:hover {
    background: var(--panel-raised);
  }
  .meta {
    display: flex;
    gap: var(--space-4);
    font-size: var(--fs-1);
    color: var(--text-3);
    white-space: nowrap;
    overflow: hidden;
  }
  time {
    min-width: 4ch;
    color: var(--amber);
  }
  .source {
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  a {
    color: var(--text);
    text-decoration: none;
    max-width: 90ch;
  }
  a:hover {
    color: var(--amber);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  a:visited {
    color: var(--text-2);
  }
  a:focus-visible {
    outline-offset: 1px;
  }
  .summary {
    max-width: 90ch;
    font-size: var(--fs-2);
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
