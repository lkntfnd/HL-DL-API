class Ui {
  helpOpen = $state(false);
  keyPrompt = $state(false);
  commandInput: HTMLInputElement | null = null;

  focusCommand(): void {
    this.commandInput?.focus();
  }

  focusPanel(panelId: string): void {
    document.getElementById(`panel-body-${panelId}`)?.focus();
  }
}

export const ui = new Ui();
