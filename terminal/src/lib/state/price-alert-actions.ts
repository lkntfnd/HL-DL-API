import type { StreamEventMap } from '../api/stream.svelte';
import { ui } from '../shell/ui.svelte';
import { flashLinked } from './flash.svelte';
import { firedText } from './price-alerts';
import { readPrefs } from './prefs';
import { workspaces } from './workspaces.svelte';

export const browserNotificationsSupported = (): boolean => typeof Notification !== 'undefined';

/** Status-line notice, panel flash and, when the user turned it on and allowed it, a browser notification. */
export function announceFired({ alert, px }: StreamEventMap['price_alert']): void {
  const text = firedText(alert, px);
  workspaces.say(text);
  flashLinked(alert.coin);
  if (
    browserNotificationsSupported() &&
    Notification.permission === 'granted' &&
    readPrefs().browserNotify
  ) {
    try {
      new Notification('Price alert', { body: text, tag: alert.id });
    } catch {
      // The notice in the status line already told the user.
    }
  }
}

/** Shows the Price tab of an ALERTS panel in the active workspace, adding the panel when none exists. */
export function openPriceTab(): void {
  ui.closeSettings();
  const existing = Object.values(workspaces.active.panels).find((p) => p.kind === 'ALERTS');
  if (existing) {
    workspaces.focus(existing.id);
    workspaces.updateSettings(existing.id, { tab: 'price' });
    ui.focusPanel(existing.id);
    return;
  }
  workspaces.addPanel('ALERTS', ui.splitDir(workspaces.active.focused));
  const id = workspaces.active.focused;
  if (id === null) return;
  workspaces.updateSettings(id, { tab: 'price' });
  ui.focusPanel(id);
}
