const PREFS_KEY = 'hldl.prefs';

function storedSingleKeys(): boolean {
  try {
    const prefs: unknown = JSON.parse(window.localStorage.getItem(PREFS_KEY) ?? '{}');
    return !(
      typeof prefs === 'object' &&
      prefs !== null &&
      'singleKeys' in prefs &&
      prefs.singleKeys === false
    );
  } catch {
    return true;
  }
}

class Ui {
  helpOpen = $state(false);
  keyPrompt = $state(false);
  singleKeys = $state(storedSingleKeys());
  commandInput: HTMLInputElement | null = null;

  setSingleKeys(on: boolean): void {
    this.singleKeys = on;
    try {
      window.localStorage.setItem(PREFS_KEY, JSON.stringify({ singleKeys: on }));
    } catch {
      // Storage blocked: the choice lasts until the tab closes.
    }
  }

  focusCommand(): void {
    this.commandInput?.focus();
  }

  focusPanel(panelId: string): void {
    document.getElementById(`panel-body-${panelId}`)?.focus();
  }
}

export const ui = new Ui();
