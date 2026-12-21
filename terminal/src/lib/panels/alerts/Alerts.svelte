<script lang="ts">
  import { useResource } from '../../data/resource.svelte';
  import { MISSING, utcDateTime } from '../../format';
  import { priceAlerts } from '../../state/price-alerts.svelte';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import { rowKeydown } from '../_misc/nav';
  import Tabs from '../_misc/Tabs.svelte';
  import '../_misc/table.css';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import PriceAlerts from './PriceAlerts.svelte';
  import type { AlertsSettings, AlertsTab } from './def';
  import {
    channelList,
    cooldown,
    DISABLED_MESSAGE,
    isDisabled,
    kindLabel,
    oneLine,
    redact,
  } from './model';

  let { panel, symbol, focused }: PanelProps<'ALERTS', AlertsSettings> = $props();

  const TABS = [
    { id: 'price', label: 'PRICE' },
    { id: 'recent', label: 'RECENT' },
    { id: 'rules', label: 'RULES' },
    { id: 'delivery', label: 'DELIVERY' },
  ] as const;

  const tab = $derived<AlertsTab>(
    panel.settings.tab === 'price' ||
      panel.settings.tab === 'rules' ||
      panel.settings.tab === 'delivery'
      ? panel.settings.tab
      : 'recent',
  );

  const recent = useResource(
    () =>
      tab === 'recent' ? { endpoint: '/api/alerts/recent.json', query: { limit: 200 } } : null,
    { everyMs: 10_000 },
  );
  const rules = useResource(
    () => (tab === 'rules' ? { endpoint: '/api/alerts/rules.json' } : null),
    {
      everyMs: 60_000,
    },
  );
  const stats = useResource(
    () => (tab === 'delivery' ? { endpoint: '/api/alerts/stats.json' } : null),
    { everyMs: 10_000 },
  );

  const view = $derived(tab === 'rules' ? rules : tab === 'delivery' ? stats : recent);

  const priceBody = $derived.by((): BodyState => {
    if (priceAlerts.load === 'failed') {
      return {
        kind: 'error',
        message: priceAlerts.error,
        retry: () => void priceAlerts.refresh(),
      };
    }
    if (priceAlerts.load === 'loading') return { kind: 'loading', what: 'price alerts' };
    if (priceAlerts.alerts.length === 0) {
      return {
        kind: 'empty',
        message: !priceAlerts.enabled
          ? 'Price alerts are off on this server.'
          : 'No price alerts. Alt+click or right-click a CHART at the level you want, or type BTC ALERT 45000.',
      };
    }
    return { kind: 'ready' };
  });

  const body = $derived.by((): BodyState => {
    if (tab === 'price') return priceBody;
    if (isDisabled(view.data)) return { kind: 'empty', message: DISABLED_MESSAGE };
    if (tab === 'recent') {
      return resourceState(recent, {
        what: 'recent alerts',
        isEmpty: (d) => d.data.length === 0,
        empty: 'No alerts have fired since the server started.',
      });
    }
    if (tab === 'rules') {
      return resourceState(rules, {
        what: 'alert rules',
        isEmpty: (d) => d.rules.length === 0,
        empty: 'The alerts file defines no rules.',
      });
    }
    return resourceState(stats, {
      what: 'delivery counters',
      isEmpty: (d) => d.channels.length === 0,
      empty: 'The alerts file defines no channels.',
    });
  });

  const channelStats = $derived(stats.data?.channels ?? []);

  function setTab(id: string) {
    workspaces.updateSettings(panel.id, {
      tab: id === 'price' || id === 'rules' || id === 'delivery' ? id : 'recent',
    });
  }

  function count(n: number): string {
    return Number.isFinite(n) ? String(n) : MISSING;
  }
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={tab === 'price' ? null : view.lastUpdated}
  stale={tab === 'price' ? false : view.stale}
>
  {#snippet controls()}
    <Tabs
      label="Alert views"
      idPrefix="alerts-{panel.id}"
      tabs={TABS}
      value={tab}
      onselect={setTab}
      fit={2}
    />
  {/snippet}
  {#snippet children()}
    <div id="alerts-{panel.id}-panel" role="tabpanel" aria-labelledby="alerts-{panel.id}-tab-{tab}">
      {#if tab === 'price'}
        <PriceAlerts panelId={panel.id} />
      {:else if tab === 'recent'}
        <table class="misc-table recent">
          <caption class="visually-hidden">
            Alerts fired since the server started, newest first.
          </caption>
          <colgroup>
            <col class="c-time" />
            <col class="c-rule" />
            <col class="c-kind" />
            <col class="c-subject" />
            <col />
          </colgroup>
          <thead>
            <tr>
              <th scope="col">TIME UTC</th>
              <th scope="col">RULE</th>
              <th scope="col">KIND</th>
              <th scope="col">SUBJECT</th>
              <th scope="col">MESSAGE</th>
            </tr>
          </thead>
          <tbody>
            {#each recent.data?.data ?? [] as alert, i (alert.id)}
              <tr tabindex={i === 0 ? 0 : -1} onkeydown={rowKeydown}>
                <td>{utcDateTime(alert.time)}</td>
                <td class="strong" title={redact(alert.rule)}>{redact(alert.rule)}</td>
                <td>{kindLabel(alert.kind)}</td>
                <td title={redact(alert.subject)}>{redact(alert.subject)}</td>
                <td title={oneLine(alert.text)}>{oneLine(alert.text)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {:else if tab === 'rules'}
        <table class="misc-table rules">
          <caption class="visually-hidden">
            Alert rules in file order. View only: rules are edited in the server's alerts file.
          </caption>
          <colgroup>
            <col />
            <col class="c-kind" />
            <col />
            <col class="c-cool" />
            <col class="c-on" />
          </colgroup>
          <thead>
            <tr>
              <th scope="col">NAME</th>
              <th scope="col">KIND</th>
              <th scope="col">CHANNELS</th>
              <th scope="col" class="num">COOLDOWN</th>
              <th scope="col">ENABLED</th>
            </tr>
          </thead>
          <tbody>
            {#each rules.data?.rules ?? [] as rule, i (rule.name)}
              <tr tabindex={i === 0 ? 0 : -1} onkeydown={rowKeydown}>
                <td class="strong" title={redact(rule.name)}>{redact(rule.name)}</td>
                <td>{kindLabel(rule.kind)}</td>
                <td title={channelList(rule.channels)}>{channelList(rule.channels)}</td>
                <td class="num">{cooldown(rule.cooldown_secs)}</td>
                <td class={rule.enabled ? 'up' : 'off'}>{rule.enabled ? 'YES' : 'NO'}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {:else}
        <dl class="totals">
          <div>
            <dt>FIRED</dt>
            <dd>{count(stats.data?.fired ?? NaN)}</dd>
          </div>
          <div>
            <dt>SUPPRESSED</dt>
            <dd>{count(stats.data?.suppressed ?? NaN)}</dd>
          </div>
          <div>
            <dt>LAGGED</dt>
            <dd>{count(stats.data?.lagged ?? NaN)}</dd>
          </div>
          <div>
            <dt>EVENTS</dt>
            <dd>{count(stats.data?.events ?? NaN)}</dd>
          </div>
        </dl>
        <table class="misc-table delivery">
          <caption class="visually-hidden">
            Delivery counters per channel since the server started.
          </caption>
          <colgroup>
            <col />
            <col class="c-kind" />
            <col class="c-n" />
            <col class="c-n" />
            <col class="c-n" />
            <col class="c-n" />
            <col class="c-n" />
          </colgroup>
          <thead>
            <tr>
              <th scope="col">CHANNEL</th>
              <th scope="col">KIND</th>
              <th scope="col" class="num">ENQUEUED</th>
              <th scope="col" class="num">DELIVERED</th>
              <th scope="col" class="num">FAILED</th>
              <th scope="col" class="num">DROPPED</th>
              <th scope="col" class="num">RETRIES</th>
            </tr>
          </thead>
          <tbody>
            {#each channelStats as ch, i (ch.name)}
              <tr tabindex={i === 0 ? 0 : -1} onkeydown={rowKeydown}>
                <td class="strong" title={redact(ch.name)}>{redact(ch.name)}</td>
                <td>{kindLabel(ch.kind)}</td>
                <td class="num">{count(ch.enqueued)}</td>
                <td class="num">{count(ch.delivered)}</td>
                <td class="num" class:bad={ch.failed > 0}>{count(ch.failed)}</td>
                <td class="num" class:bad={ch.dropped > 0}>{count(ch.dropped)}</td>
                <td class="num">{count(ch.retries)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    </div>
  {/snippet}
</PanelFrame>

<style>
  .recent {
    min-width: calc(60ch + 10 * var(--space-3));
  }
  .rules {
    min-width: calc(56ch + 10 * var(--space-3));
  }
  .delivery {
    min-width: calc(70ch + 14 * var(--space-3));
  }
  .c-time {
    width: calc(19ch + 2 * var(--space-3));
  }
  .c-rule {
    width: calc(18ch + 2 * var(--space-3));
  }
  .c-kind {
    width: calc(16ch + 2 * var(--space-3));
  }
  .c-subject {
    width: calc(22ch + 2 * var(--space-3));
  }
  .c-cool {
    width: calc(10ch + 2 * var(--space-3));
  }
  .c-on {
    width: calc(8ch + 2 * var(--space-3));
  }
  .c-n {
    width: calc(10ch + 2 * var(--space-3));
  }
  .off {
    color: var(--text-3);
  }
  .bad {
    color: var(--down);
    font-weight: 700;
  }
  .totals {
    display: flex;
    gap: var(--space-6);
    height: var(--bar-h);
    align-items: center;
    padding: 0 var(--space-4);
    border-bottom: 1px solid var(--rule);
    color: var(--text-3);
    font-size: var(--fs-2);
  }
  .totals div {
    display: flex;
    gap: var(--space-3);
  }
  dd {
    margin: 0;
    color: var(--text);
    font-weight: 700;
  }
</style>
