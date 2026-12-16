<script lang="ts">
  import { tick } from 'svelte';
  import { stream } from '../../api/stream.svelte';
  import { clock } from '../../data/clock.svelte';
  import { useResource } from '../../data/resource.svelte';
  import { age, utcDateTime } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import {
    countLabel,
    HeldList,
    ScrollPin,
    ThrottledAnnouncement,
  } from '../_feeds/scroll-pin.svelte';
  import Segmented from '../_market/Segmented.svelte';
  import { rowTarget } from '../_positions/table';
  import { SORT_OPTIONS, type XfeedSettings } from './def';
  import {
    compactCount,
    mergePosts,
    parsePost,
    parseXFeed,
    type PostSort,
    type XPost,
  } from './posts';

  let { panel, symbol, focused }: PanelProps<'XFEED', XfeedSettings> = $props();

  const LIVE_CAP = 100;
  const settings = $derived(panel.settings);
  const sort = $derived<PostSort>(settings.sort === 'recent' ? 'recent' : 'engagement');

  const feed = useResource(() => ({ endpoint: '/api/x/posts', query: { limit: 100, sort } }), {
    everyMs: 60_000,
    parse: parseXFeed,
  });

  let live = $state.raw<XPost[]>([]);
  const enabled = $derived(feed.data?.enabled === true);

  // Subscribe only once the server says the feed is on: an older server refuses the x topic for the whole stream.
  $effect(() => {
    if (!enabled) return;
    return stream.on('x_post', (raw) => {
      const post = parsePost(raw);
      if (post) live = mergePosts(live, [post], 'recent', LIVE_CAP);
    });
  });

  const posts = $derived(mergePosts(feed.data?.items ?? [], live, sort));
  const pin = new ScrollPin('max(var(--row-h), 24px)');
  const held = new HeldList(
    () => posts,
    (p) => p.id,
    pin,
  );
  const fresh = $derived(held.fresh.length);
  const announcement = new ThrottledAnnouncement(
    () => fresh,
    (n) => countLabel(n, 'post', 'posts'),
  );
  const off = $derived(feed.data !== null && !feed.data.enabled && feed.data.items.length === 0);

  let activeId = $state<string | null>(null);
  const activeIndex = $derived(
    Math.max(
      0,
      held.shown.findIndex((p) => p.id === activeId),
    ),
  );
  let list = $state<HTMLOListElement>();

  async function moveTo(index: number) {
    const post = held.shown[index];
    if (!post) return;
    activeId = post.id;
    await tick();
    list?.querySelector<HTMLElement>(`a[data-id="${CSS.escape(post.id)}"]`)?.focus();
  }

  async function showFresh() {
    held.release();
    await tick();
    list?.querySelector<HTMLElement>('a')?.focus();
  }

  function onItemKey(e: KeyboardEvent, index: number) {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const target = rowTarget(e.key, index, held.shown.length);
    if (target === null) return;
    e.preventDefault();
    void moveTo(target);
  }

  const body = $derived.by((): BodyState => {
    const data = feed.data;
    if (data && !data.enabled && data.reason === 'error' && data.items.length === 0) {
      return {
        kind: 'error',
        message: 'The server could not read posts from X. It retries on its own schedule.',
        retry: () => feed.refresh(),
      };
    }
    if (data && !data.enabled && data.items.length === 0) return { kind: 'ready' };
    return resourceState(feed, {
      what: 'X posts',
      isEmpty: (d) => d.items.length === 0 && live.length === 0,
      empty: 'X returned no posts for the server search query yet.',
    });
  });

  const counts = (p: XPost) =>
    [
      ['likes', p.likes],
      ['reposts', p.reposts],
      ['replies', p.replies],
      ['views', p.views],
    ] as const;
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
    <fieldset disabled={off}>
      <Segmented
        label="Order"
        value={sort}
        options={SORT_OPTIONS}
        onchange={(v) => workspaces.updateSettings(panel.id, { sort: v })}
        fit={2}
      />
    </fieldset>
  {/snippet}
  {#snippet children()}
    {#if off}
      <div class="off">
        <p>The X feed is off on this server.</p>
        <p>
          To turn it on, set <code>HLDL_X_BEARER_TOKEN</code> to an X API bearer token in the server
          environment and restart <code>hldl-server</code>. <code>HLDL_X_QUERY</code> sets the search
          query.
        </p>
      </div>
    {:else}
      <div class="feed" {@attach pin.attach}>
        {#if fresh > 0}
          <button type="button" class="fresh" onclick={showFresh}>
            {fresh} new {fresh === 1 ? 'post' : 'posts'}. Show them
          </button>
        {/if}
        <ol
          bind:this={list}
          role="list"
          aria-label={sort === 'engagement'
            ? 'Posts, most engagement first'
            : 'Posts, newest first'}
        >
          {#each held.shown as post, i (post.id)}
            <li>
              <div class="head">
                <span class="author">{post.author}</span>
                <span class="handle">@{post.handle}</span>
                <time datetime={isoTime(post.created)} title="{utcDateTime(post.created)} UTC">
                  {age(post.created, clock.now)}
                </time>
              </div>
              <p class="text">{post.text}</p>
              <div class="foot">
                <dl>
                  {#each counts(post) as [name, value] (name)}
                    <div>
                      <dt>{name}</dt>
                      <dd>{compactCount(value)}</dd>
                    </div>
                  {/each}
                </dl>
                <a
                  href={post.url}
                  target="_blank"
                  rel="noopener noreferrer"
                  data-id={post.id}
                  tabindex={i === activeIndex ? 0 : -1}
                  onkeydown={(e) => onItemKey(e, i)}
                  onfocus={() => (activeId = post.id)}
                >
                  OPEN<span class="visually-hidden">
                    post by {post.author} on X, opens in a new tab
                  </span>
                </a>
              </div>
            </li>
          {/each}
        </ol>
        <p class="visually-hidden" role="status">{announcement.text}</p>
      </div>
    {/if}
  {/snippet}
</PanelFrame>

<style>
  fieldset {
    display: contents;
    border: 0;
  }
  fieldset:disabled :global(button),
  fieldset:disabled :global(select) {
    opacity: 0.4;
    pointer-events: none;
  }
  .off {
    display: grid;
    gap: var(--space-4);
    padding: var(--space-5);
    max-width: 60ch;
    color: var(--text-2);
  }
  .off p:first-child {
    color: var(--text);
  }
  code {
    font: inherit;
    color: var(--amber);
  }
  .feed {
    min-height: 100%;
  }
  .fresh {
    position: sticky;
    top: 0;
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
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--rule);
  }
  li:hover {
    background: var(--panel-raised);
  }
  .head {
    display: flex;
    gap: var(--space-4);
    align-items: baseline;
    white-space: nowrap;
    overflow: hidden;
  }
  .author {
    color: var(--text);
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .handle {
    color: var(--text-3);
    font-size: var(--fs-2);
  }
  time {
    margin-left: auto;
    color: var(--amber);
    font-size: var(--fs-1);
  }
  .text {
    max-width: 80ch;
    color: var(--text-2);
    white-space: pre-line;
    overflow-wrap: anywhere;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    font-size: var(--fs-1);
  }
  dl {
    display: flex;
    gap: var(--space-5);
    margin: 0;
  }
  dl div {
    display: flex;
    gap: var(--space-2);
  }
  dt {
    color: var(--text-3);
    text-transform: uppercase;
  }
  dd {
    margin: 0;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }
  a {
    position: relative;
    margin-left: auto;
    padding: 0 var(--space-2);
    border: 1px solid var(--rule-strong);
    color: var(--text-3);
    text-decoration: none;
  }
  a::after {
    content: '';
    position: absolute;
    inset: -4px 0;
  }
  a:hover {
    border-color: var(--amber);
    color: var(--amber);
  }
</style>
