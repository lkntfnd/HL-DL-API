import type { SplitDir } from '../state/layout';
import { readPrefs, writePrefs } from '../state/prefs';

export type SettingsSection =
  'appearance' | 'notifications' | 'keyboard' | 'workspaces' | 'account';

class Ui {
  helpOpen = $state(false);
  keyPrompt = $state(false);
  singleKeys = $state(readPrefs().singleKeys);
  settingsOpen = $state(false);
  /** Section to scroll to when Settings opens; cleared once shown. */
  settingsTarget = $state<SettingsSection | null>(null);
  onboardingOpen = $state(false);
  /** Open add-panel catalog over a workspace, with its initial search text. */
  catalog = $state<{ query: string } | null>(null);
  commandInput: HTMLInputElement | null = null;

  setSingleKeys(on: boolean): void {
    this.singleKeys = on;
    // When storage is blocked the choice lasts until the tab closes.
    writePrefs({ singleKeys: on });
  }

  openSettings(section: SettingsSection | null = null): void {
    this.settingsOpen = true;
    this.settingsTarget = section;
    this.helpOpen = false;
    this.catalog = null;
  }

  closeSettings(): void {
    this.settingsOpen = false;
    this.settingsTarget = null;
  }

  /** Splits along the longer side of the panel, so a new panel gets the most room. */
  splitDir(panelId: string | null): SplitDir {
    const box =
      panelId === null ? null : document.getElementById(`panel-body-${panelId}`)?.parentElement;
    if (!box) return 'row';
    const { width, height } = box.getBoundingClientRect();
    return width >= height * 1.2 ? 'row' : 'col';
  }

  focusCommand(): void {
    this.commandInput?.focus();
  }

  /** Focuses a panel body, or the add-panel search of an empty workspace. */
  focusPanel(panelId: string | null): void {
    const target =
      panelId === null
        ? document.getElementById('catalog-search')
        : document.getElementById(`panel-body-${panelId}`);
    target?.focus();
  }
}

export const ui = new Ui();
