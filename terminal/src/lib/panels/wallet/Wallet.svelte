<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { get, type JsonOf } from '../../api/client';
  import { clock } from '../../data/clock.svelte';
  import {
    age,
    direction,
    price,
    signedSize,
    signedUsd,
    size,
    usd,
    utcDateTime,
    utcTime,
  } from '../../format';
  import { ui } from '../../shell/ui.svelte';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import type { BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import { upstreamErrorMessage } from '../_positions/errors';
  import { OnDemand } from '../_positions/ondemand.svelte';
  import SortHeader from '../_positions/SortHeader.svelte';
  import { ariaSort, nextSort, rowTarget, sortBy, type SortDir } from '../_positions/table';
  import WalletCell from '../_positions/WalletCell.svelte';
  import { addressProblem, NO_IDENTITY, parseAddress } from '../_positions/wallet';
  import '../_positions/table.css';
  import '../toolbar.css';
  import { fit } from '../../ui/fit';
  import {
    parseAccount,
    parseOrders,
    type Account,
    type OpenOrder,
    type WalletPosition,
  } from './account';
  import type { WalletSettings, WalletTab } from './def';

  let { panel, symbol, focused }: PanelProps<'WALLET', WalletSettings> = $props();

  type Fills = JsonOf<'/api/user/{address}/fills'>;
  type Flow = JsonOf<'/api/user/{address}/flow'>;

  const TABS: { id: WalletTab; label: string }[] = [
    { id: 'positions', label: 'POSITIONS' },
    { id: 'orders', label: 'ORDERS' },
    { id: 'fills', label: 'FILLS' },
    { id: 'flow', label: 'NET FLOW' },
  ];
  type Window = '1h' | '24h' | '3d';
  const MINUTES: Record<Window, number> = { '1h': 60, '24h': 1_440, '3d': 4_320 };
  const FILLS_LIMIT = 200;

  const settings = $derived(panel.settings);
  const view = $state<{ tab: WalletTab; window: Window }>({ tab: 'positions', window: '24h' });
  const address = $derived(parseAddress(settings.address));
  const minutes = $derived(MINUTES[view.window]);

  const account = new OnDemand<Account>();
  const orders = new OnDemand<OpenOrder[]>();
  const fills = new OnDemand<Fills>();
  const flow = new OnDemand<Flow>();

  function loadAccount(addr: string) {
    void account.load(addr, (signal) =>
      get('/api/account/{address}', { path: { address: addr } }, { signal }).then(parseAccount),
    );
  }

  function loadTab(tab: WalletTab, addr: string, force: boolean) {
    const windowKey = `${addr}|${minutes}`;
    if (tab === 'orders' && (force || orders.key !== addr)) {
      void orders.load(addr, (signal) =>
        get('/api/hl/open_orders/{address}', { path: { address: addr } }, { signal }).then(
          parseOrders,
        ),
      );
    } else if (tab === 'fills' && (force || fills.key !== windowKey)) {
      void fills.load(windowKey, (signal) =>
        get(
          '/api/user/{address}/fills',
          { path: { address: addr }, query: { minutes, limit: FILLS_LIMIT } },
          { signal },
        ),
      );
    } else if (tab === 'flow' && (force || flow.key !== windowKey)) {
      void flow.load(windowKey, (signal) =>
        get(
          '/api/user/{address}/flow',
          { path: { address: addr }, query: { minutes } },
          { signal },
        ),
      );
    }
  }

  $effect(() => {
    const addr = address;
    untrack(() => {
      for (const loader of [account, orders, fills, flow]) loader.reset();
      if (addr !== null) loadAccount(addr);
    });
  });

  $effect(() => {
    const addr = address;
    const tab = view.tab;
    void minutes;
    if (addr !== null) untrack(() => loadTab(tab, addr, false));
  });

  $effect(() => () => {
    for (const loader of [account, orders, fills, flow]) loader.abort();
  });

  function refresh() {
    if (address === null) return;
    loadAccount(address);
    loadTab(view.tab, address, true);
  }

  function save(patch: Partial<WalletSettings>) {
    workspaces.updateSettings(panel.id, patch);
  }

  const body = $derived.by((): BodyState => {
    if (address === null || account.data !== null) return { kind: 'ready' };
    if (account.error) {
      return {
        kind: 'error',
        message: upstreamErrorMessage(account.error, account.failedAt ?? clock.now),
        retry: refresh,
      };
    }
    return { kind: 'loading', what: 'the account from Hyperliquid' };
  });

  let draft = $state('');
  let draftProblem = $state<string | null>(null);
  let editing = $state(false);
  const showForm = $derived(address === null || editing);

  function submit(e: SubmitEvent) {
    e.preventDefault();
    draftProblem = addressProblem(draft);
    const parsed = parseAddress(draft);
    if (parsed === null) return;
    editing = false;
    draft = '';
    save({ address: parsed });
    void focusAfterForm();
  }

  function cancelEditing() {
    editing = false;
    draft = '';
    draftProblem = null;
    void focusAfterForm();
  }

  async function focusAfterForm() {
    await tick();
    const change = document.getElementById(`wallet-change-${panel.id}`);
    if (change) change.focus();
    else ui.focusPanel(panel.id);
  }

  async function startEditing() {
    editing = true;
    draftProblem = null;
    await tick();
    document.getElementById(`wallet-input-${panel.id}`)?.focus();
  }

  function escapeForm(e: KeyboardEvent) {
    if (e.key !== 'Escape' || !editing) return;
    e.preventDefault();
    e.stopPropagation();
    cancelEditing();
  }

  function onRootKey(e: KeyboardEvent) {
    const target = e.target as HTMLElement;
    if (target.closest('input, select, textarea') || e.altKey || e.ctrlKey || e.metaKey) return;
    if ((e.key === 'r' || e.key === 'R') && address !== null) {
      e.preventDefault();
      refresh();
    }
  }

  async function onTabKey(e: KeyboardEvent, index: number) {
    const moves: Record<string, number> = {
      ArrowRight: (index + 1) % TABS.length,
      ArrowLeft: (index - 1 + TABS.length) % TABS.length,
      Home: 0,
      End: TABS.length - 1,
    };
    const next = moves[e.key];
    if (next === undefined) return;
    e.preventDefault();
    view.tab = TABS[next]!.id;
    await tick();
    document.getElementById(`${panel.id}-tab-${TABS[next]!.id}`)?.focus();
  }

  type PosKey = 'coin' | 'value' | 'pnl' | 'distance' | 'leverage';
  let posSort = $state<{ key: PosKey; dir: SortDir }>({ key: 'value', dir: 'desc' });
  const POS_VALUE: Record<PosKey, (p: WalletPosition) => number | string | null> = {
    coin: (p) => p.coin,
    value: (p) => p.value,
    pnl: (p) => p.pnl,
    distance: (p) => p.distance,
    leverage: (p) => p.leverage,
  };
  const positions = $derived(
    account.data
      ? sortBy(account.data.positions, POS_VALUE[posSort.key], posSort.dir, (a, b) =>
          a.coin.localeCompare(b.coin),
        )
      : [],
  );
  let activeCoin = $state<string | null>(null);
  const activeIndex = $derived(
    Math.max(
      0,
      positions.findIndex((p) => p.coin === activeCoin),
    ),
  );
  let posBody = $state<HTMLTableSectionElement>();

  async function onPosKey(e: KeyboardEvent, p: WalletPosition, index: number) {
    const target = rowTarget(e.key, index, positions.length);
    if (target !== null) {
      e.preventDefault();
      activeCoin = positions[target]!.coin;
      await tick();
      posBody?.querySelector<HTMLElement>(`tr[data-key="${CSS.escape(activeCoin)}"]`)?.focus();
    } else if (e.key === 'Enter') {
      e.preventDefault();
      setCoin(p.coin);
    }
  }

  function setCoin(coin: string) {
    activeCoin = coin;
    workspaces.setSymbol(coin, panel.id);
  }

  const flowRows = $derived(
    flow.data?.coins
      ? Object.entries(flow.data.coins)
          .map(([coin, c]) => ({ coin, ...c }))
          .sort((a, b) => Math.abs(b.net_usd) - Math.abs(a.net_usd))
      : [],
  );

  function tabError(loader: OnDemand<unknown>): string | null {
    return loader.error ? upstreamErrorMessage(loader.error, loader.failedAt ?? clock.now) : null;
  }

  const lev = (v: number | null) => (v === null ? '--' : v.toFixed(1));
</script>

<PanelFrame panel={panel as PanelInstance} {symbol} {focused} {body} updated={account.fetchedAt}>
  {#snippet children()}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="wallet pcontain" onkeydown={onRootKey}>
      {#if showForm}
        <form class="entry" onsubmit={submit} novalidate>
          <label for="wallet-input-{panel.id}">WALLET ADDRESS</label>
          <input
            id="wallet-input-{panel.id}"
            type="text"
            spellcheck="false"
            autocomplete="off"
            placeholder="0x followed by 40 hex characters"
            maxlength="64"
            bind:value={draft}
            aria-invalid={draftProblem !== null}
            aria-describedby="wallet-help-{panel.id}"
            oninput={() => (draftProblem = null)}
            onkeydown={escapeForm}
          />
          <button type="submit" onkeydown={escapeForm}>INSPECT</button>
          {#if editing}
            <button type="button" onclick={cancelEditing} onkeydown={escapeForm}>CANCEL</button>
          {/if}
          <p id="wallet-help-{panel.id}" class:problem={draftProblem !== null} aria-live="polite">
            {draftProblem ??
              'Paste a Hyperliquid address, or type WALLET 0x... in the command line. Data comes from Hyperliquid and counts against this key’s request budget.'}
          </p>
        </form>
      {/if}
      {#if address !== null && account.data}
        {@const s = account.data.summary}
        <div class="ptoolbar head" {@attach fit}>
          <WalletCell {address} identity={NO_IDENTITY} tabbable />
          <button type="button" id="wallet-change-{panel.id}" onclick={startEditing}>
            CHANGE
          </button>
          <button type="button" aria-keyshortcuts="R" onclick={refresh} disabled={account.loading}>
            {account.loading ? 'LOADING' : 'REFRESH (R)'}
          </button>
          <span class="count" data-fit={account.error ? undefined : 1}>
            {#if account.error}
              <span class="problem">
                {upstreamErrorMessage(account.error, account.failedAt ?? clock.now)}
              </span>
            {:else}
              AS OF {utcTime(account.data.time ?? account.fetchedAt)} UTC
            {/if}
          </span>
        </div>
        <dl class="summary">
          <div>
            <dt>ACCOUNT VALUE</dt>
            <dd>{usd(s.accountValue)}</dd>
          </div>
          <div>
            <dt>MARGIN USED</dt>
            <dd>{usd(s.marginUsed)}</dd>
          </div>
          <div>
            <dt>WITHDRAWABLE</dt>
            <dd>{usd(s.withdrawable)}</dd>
          </div>
          <div>
            <dt>NOTIONAL</dt>
            <dd>{usd(s.notional)}</dd>
          </div>
          <div>
            <dt>LEVERAGE</dt>
            <dd>{s.leverage === null ? '--' : `${s.leverage.toFixed(2)}×`}</dd>
          </div>
        </dl>
        <div class="tabs" role="tablist" aria-label="Wallet sections">
          {#each TABS as tab, i (tab.id)}
            <button
              type="button"
              role="tab"
              id="{panel.id}-tab-{tab.id}"
              aria-selected={view.tab === tab.id}
              aria-controls="{panel.id}-tabpanel-{tab.id}"
              tabindex={view.tab === tab.id ? 0 : -1}
              onclick={() => (view.tab = tab.id)}
              onkeydown={(e) => onTabKey(e, i)}
            >
              {tab.label}{tab.id === 'positions' ? ` ${account.data.positions.length}` : ''}
            </button>
          {/each}
          {#if view.tab === 'fills' || view.tab === 'flow'}
            <label class="window">
              <span>WINDOW</span>
              <select
                value={view.window}
                onchange={(e) => (view.window = e.currentTarget.value as Window)}
              >
                <option value="1h">1H</option>
                <option value="24h">24H</option>
                <option value="3d">3D</option>
              </select>
            </label>
          {/if}
        </div>
        <div
          class="tabpanel"
          role="tabpanel"
          id="{panel.id}-tabpanel-{view.tab}"
          aria-labelledby="{panel.id}-tab-{view.tab}"
        >
          {#if view.tab === 'positions'}
            {#if positions.length === 0}
              <p class="note">This wallet has no open perp positions on the main dex.</p>
            {:else}
              <table class="ptable">
                <caption class="visually-hidden">
                  Open positions. Enter or click on a row sets its coin for this panel's link group.
                </caption>
                <thead>
                  <tr>
                    {#each [['coin', 'COIN', false], ['side', 'SIDE', false], ['size', 'SIZE', true], ['value', 'VALUE', true], ['entry', 'ENTRY', true], ['mark', 'MARK', true], ['pnl', 'UPNL', true], ['leverage', 'LEV ×', true], ['liq', 'LIQ PX', true], ['distance', 'DIST %', true], ['margin', 'MARGIN', true]] as const as [key, label, numeric] (key)}
                      {#if key === 'coin' || key === 'value' || key === 'pnl' || key === 'leverage' || key === 'distance'}
                        <SortHeader
                          {label}
                          {numeric}
                          sort={ariaSort(posSort, key)}
                          onsort={() =>
                            (posSort = nextSort(
                              posSort,
                              key,
                              key === 'coin' || key === 'distance' ? 'asc' : 'desc',
                            ))}
                        />
                      {:else}
                        <th scope="col" class:num={numeric}>{label}</th>
                      {/if}
                    {/each}
                  </tr>
                </thead>
                <tbody bind:this={posBody}>
                  {#each positions as p, i (p.coin)}
                    <tr
                      data-key={p.coin}
                      tabindex={i === activeIndex ? 0 : -1}
                      data-selected={p.coin === activeCoin ? '' : undefined}
                      class:linked={p.coin === symbol}
                      onclick={() => setCoin(p.coin)}
                      onkeydown={(e) => onPosKey(e, p, i)}
                    >
                      <td class="coin strong">{p.coin}</td>
                      <td class={p.side === 'long' ? 'up' : 'down'}>
                        {p.side === 'long' ? 'LONG' : 'SHORT'}
                      </td>
                      <td class="num">{size(p.size)}</td>
                      <td class="num strong">{usd(p.value)}</td>
                      <td class="num">{price(p.entry)}</td>
                      <td class="num">{price(p.mark)}</td>
                      <td class="num {direction(p.pnl)}">{signedUsd(p.pnl)}</td>
                      <td class="num">{lev(p.leverage)}</td>
                      <td class="num">{price(p.liq)}</td>
                      <td class="num strong">
                        {p.distance === null ? '--' : p.distance.toFixed(2)}
                      </td>
                      <td class="num">{usd(p.marginUsed)}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
          {:else if view.tab === 'orders'}
            {#if tabError(orders)}
              <p class="note problem">{tabError(orders)}</p>
            {:else if orders.data === null}
              <p class="note">Loading open orders.</p>
            {:else if orders.data.length === 0}
              <p class="note">No open orders on the main dex.</p>
            {:else}
              <table class="ptable">
                <caption class="visually-hidden">Open orders, newest first.</caption>
                <thead>
                  <tr>
                    <th scope="col">PLACED UTC</th>
                    <th scope="col">COIN</th>
                    <th scope="col">SIDE</th>
                    <th scope="col">TYPE</th>
                    <th scope="col" class="num">PRICE</th>
                    <th scope="col" class="num">SIZE</th>
                    <th scope="col" class="num">FILLED</th>
                    <th scope="col">FLAGS</th>
                  </tr>
                </thead>
                <tbody>
                  {#each orders.data as o (o.oid)}
                    <tr class="static">
                      <td>{utcDateTime(o.time)}</td>
                      <td class="strong">{o.coin}</td>
                      <td class={o.side === 'BUY' ? 'up' : 'down'}>{o.side}</td>
                      <td>{o.kind.toUpperCase()}</td>
                      <td class="num">{price(o.price)}</td>
                      <td class="num">{size(o.size)}</td>
                      <td class="num">
                        {o.original === null || o.size === null ? '--' : size(o.original - o.size)}
                      </td>
                      <td>
                        {[o.reduceOnly ? 'REDUCE' : null, o.trigger ? `TRIG ${o.trigger}` : null]
                          .filter(Boolean)
                          .join(' ') || '--'}
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
          {:else if view.tab === 'fills'}
            {#if tabError(fills)}
              <p class="note problem">{tabError(fills)}</p>
            {:else if fills.data === null}
              <p class="note">Loading fills of the last {view.window}.</p>
            {:else if fills.data.fills.length === 0}
              <p class="note">No fills since {utcDateTime(fills.data.since_ms)} UTC.</p>
            {:else}
              {@const f = fills.data}
              <p class="line">
                {f.count} FILLS SINCE {utcDateTime(f.since_ms)} UTC
                <span>
                  PNL <b class={direction(f.page_summary.total_pnl)}>
                    {signedUsd(f.page_summary.total_pnl)}
                  </b>
                </span>
                <span>VOL <b>{usd(f.page_summary.total_volume)}</b></span>
                <span>FEES <b>{usd(f.page_summary.total_fees)}</b></span>
                {#if f.truncated}<span class="problem">
                    NEWEST {f.limit} SHOWN; NET FLOW HAS THE WINDOW TOTAL
                  </span>{/if}
              </p>
              <table class="ptable">
                <caption class="visually-hidden">Fills, newest first.</caption>
                <thead>
                  <tr>
                    <th scope="col">TIME UTC</th>
                    <th scope="col">COIN</th>
                    <th scope="col">DIRECTION</th>
                    <th scope="col" class="num">PRICE</th>
                    <th scope="col" class="num">SIZE</th>
                    <th scope="col" class="num">NOTIONAL</th>
                    <th scope="col" class="num">CLOSED PNL</th>
                    <th scope="col" class="num">FEE</th>
                  </tr>
                </thead>
                <tbody>
                  {#each f.fills as fill (fill.tid)}
                    <tr class="static">
                      <td>{utcTime(fill.time)}</td>
                      <td class="strong">{fill.coin}</td>
                      <td class={fill.side === 'buy' ? 'up' : 'down'}>
                        {fill.dir.toUpperCase()}{fill.liquidation ? ' LIQ' : ''}
                      </td>
                      <td class="num">{price(fill.px)}</td>
                      <td class="num">{size(fill.sz)}</td>
                      <td class="num">{usd(fill.px * fill.sz)}</td>
                      <td class="num {direction(fill.closed_pnl)}">{signedUsd(fill.closed_pnl)}</td>
                      <td class="num">{usd(fill.fee)}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
          {:else if tabError(flow)}
            <p class="note problem">{tabError(flow)}</p>
          {:else if flow.data === null}
            <p class="note">Loading net flow of the last {view.window}.</p>
          {:else}
            {@const w = flow.data}
            <p class="line">
              {w.count} FILLS SINCE {utcDateTime(w.since_ms)} UTC
              <span>BOUGHT <b>{usd(w.bought_usd)}</b></span>
              <span>SOLD <b>{usd(w.sold_usd)}</b></span>
              <span>NET <b class={direction(w.net_usd)}>{signedUsd(w.net_usd)}</b></span>
              {#if w.truncated}<span class="problem">
                  PARTIAL: THE WINDOW HAS MORE FILLS THAN WERE READ
                </span>{/if}
            </p>
            {#if flowRows.length === 0}
              <p class="note">No fills in this window.</p>
            {:else}
              <table class="ptable">
                <caption class="visually-hidden">
                  Net flow per coin, largest net first. Positive net is buying.
                </caption>
                <thead>
                  <tr>
                    <th scope="col">COIN</th>
                    <th scope="col" class="num">BOUGHT</th>
                    <th scope="col" class="num">SOLD</th>
                    <th scope="col" class="num">NET</th>
                    <th scope="col" class="num">NET SIZE</th>
                    <th scope="col" class="num">FILLS</th>
                  </tr>
                </thead>
                <tbody>
                  {#each flowRows as r (r.coin)}
                    <tr class="static">
                      <td class="strong">{r.coin}</td>
                      <td class="num">{usd(r.bought_usd)}</td>
                      <td class="num">{usd(r.sold_usd)}</td>
                      <td class="num strong {direction(r.net_usd)}">{signedUsd(r.net_usd)}</td>
                      <td class="num {direction(r.net_sz)}">{signedSize(r.net_sz)}</td>
                      <td class="num">{r.count}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
          {/if}
          {#if view.tab !== 'positions'}
            {@const loader = view.tab === 'orders' ? orders : view.tab === 'fills' ? fills : flow}
            {#if loader.fetchedAt !== null}
              <p class="age">READ {age(loader.fetchedAt, clock.now)} AGO. PRESS R TO REFRESH.</p>
            {/if}
          {/if}
        </div>
      {/if}
    </div>
  {/snippet}
</PanelFrame>

<style>
  .entry {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-5) var(--space-4);
    border-bottom: 1px solid var(--rule);
    color: var(--text-2);
    font-size: var(--fs-2);
  }
  .entry input {
    flex: 0 1 46ch;
    min-width: 24ch;
    height: var(--bar-h);
    padding: 0 var(--space-3);
    background: var(--ground);
    border: 1px solid var(--rule-strong);
    color: var(--text);
    caret-color: var(--amber);
  }
  .entry input[aria-invalid='true'] {
    border-color: var(--down);
  }
  .entry button,
  .head button {
    height: var(--bar-h);
    padding: 0 var(--space-4);
    background: transparent;
    border: 1px solid var(--rule-strong);
    color: var(--text-2);
  }
  .entry button[type='submit'] {
    background: var(--amber);
    border-color: var(--amber);
    color: var(--on-amber);
    font-weight: 700;
  }
  .entry button:hover,
  .head button:hover:not(:disabled) {
    border-color: var(--amber);
    color: var(--amber);
  }
  .entry button[type='submit']:hover {
    background: var(--amber-hover);
    color: var(--on-amber);
  }
  .entry p {
    flex-basis: 100%;
    max-width: 72ch;
  }
  .head {
    position: static;
  }
  .head button {
    height: calc(var(--bar-h) - 6px);
  }
  .problem {
    color: var(--down);
  }
  .summary {
    display: flex;
    flex-wrap: wrap;
    margin: 0;
    border-bottom: 1px solid var(--rule);
  }
  .summary div {
    padding: var(--space-3) var(--space-5);
    border-right: 1px solid var(--rule);
  }
  .summary dt {
    color: var(--text-3);
    font-size: var(--fs-1);
  }
  .summary dd {
    margin: 0;
    color: var(--text);
    font-size: var(--fs-4);
    font-weight: 700;
    text-align: right;
  }
  .tabs {
    display: flex;
    align-items: stretch;
    height: var(--bar-h);
    border-bottom: 1px solid var(--rule);
  }
  [role='tab'] {
    position: relative;
    padding: 0 var(--space-5);
    background: transparent;
    border: 0;
    border-right: 1px solid var(--rule);
    color: var(--text-3);
    font-size: var(--fs-2);
  }
  [role='tab']::after {
    content: '';
    position: absolute;
    inset: -1px 0;
  }
  [role='tab']:hover {
    color: var(--text);
  }
  [role='tab'][aria-selected='true'] {
    background: var(--amber);
    color: var(--on-amber);
    font-weight: 700;
  }
  [role='tab'][aria-selected='true']:focus-visible,
  .entry button[type='submit']:focus-visible {
    outline-color: var(--on-amber);
  }
  .window {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-left: auto;
    padding: 0 var(--space-4);
    color: var(--text-2);
    font-size: var(--fs-2);
  }
  .window select {
    height: calc(var(--bar-h) - 6px);
    background: var(--ground);
    border: 1px solid var(--rule-strong);
    color: var(--text);
  }
  .note,
  .line,
  .age {
    padding: var(--space-3) var(--space-4);
    color: var(--text-2);
    font-size: var(--fs-2);
    max-width: 80ch;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
    max-width: none;
    border-bottom: 1px solid var(--rule);
  }
  .line b {
    color: var(--text);
  }
  .line b.up {
    color: var(--up);
  }
  .line b.down {
    color: var(--down);
  }
  .age {
    color: var(--text-3);
  }
  tr.static {
    cursor: default;
  }
  table {
    table-layout: auto;
  }
</style>
