import { workspaces } from '../state/workspaces.svelte';
import { runCommand } from './run';

export function openWallet(address: string, fromPanelId: string): void {
  const normalized = address.toLowerCase();
  const target = Object.values(workspaces.active.panels).find(
    (p) => p.kind === 'WALLET' && p.id !== fromPanelId,
  );
  if (target) {
    workspaces.updateSettings(target.id, { address: normalized });
    return;
  }
  workspaces.split('row', fromPanelId);
  runCommand({ type: 'wallet', address: normalized });
}
