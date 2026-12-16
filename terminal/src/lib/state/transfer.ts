import { IMPORT_MAX_BYTES } from './manage';
import { workspaces } from './workspaces.svelte';

export function exportWorkspaces(all: boolean): string {
  const { text, name } = workspaces.exportText(all);
  const url = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
  const link = document.createElement('a');
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  return name;
}

/** Opens the file picker; call from a user gesture. The result lands in the status line. */
export function pickWorkspaceFile(): void {
  const input = document.createElement('input');
  input.type = 'file';
  input.accept = '.json,application/json';
  input.addEventListener('change', async () => {
    const file = input.files?.[0];
    if (!file) return;
    if (file.size > IMPORT_MAX_BYTES) {
      workspaces.say(`The file is larger than ${IMPORT_MAX_BYTES / 1024} KiB.`);
      return;
    }
    try {
      workspaces.importText(await file.text());
    } catch {
      workspaces.say('The file could not be read.');
    }
  });
  input.click();
}
