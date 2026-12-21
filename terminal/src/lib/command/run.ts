import { panelDef } from '../panels/registry';
import { ui } from '../shell/ui.svelte';
import { explainPriceAlertError } from '../api/price-alerts';
import { auth } from '../state/auth.svelte';
import { directionMark, levelText } from '../state/price-alerts';
import { priceAlerts } from '../state/price-alerts.svelte';
import { exportWorkspaces, pickWorkspaceFile } from '../state/transfer';
import { workspaces } from '../state/workspaces.svelte';
import type { Command } from './parse';

export interface RunResult {
  ok: boolean;
  message: string;
}

const done = (message: string): RunResult => ({ ok: true, message });
const refuse = (message: string): RunResult => ({ ok: false, message });

const KEEPS_VIEW = new Set<Command['type']>([
  'alert',
  'settings',
  'help',
  'key',
  'logout',
  'export',
  'import',
]);

export function runCommand(command: Command): RunResult | Promise<RunResult> {
  const active = workspaces.active;
  const focused = active.focused === null ? undefined : active.panels[active.focused];
  if (!KEEPS_VIEW.has(command.type)) ui.closeSettings();
  switch (command.type) {
    case 'function': {
      workspaces.setKind(command.kind);
      if (command.symbol !== null) workspaces.setSymbol(command.symbol);
      const mnemonic = panelDef(command.kind).mnemonic;
      return done(command.symbol ? `${command.symbol} ${mnemonic}` : mnemonic);
    }
    case 'symbol': {
      if (focused && focused.link === null && !panelDef(focused.kind).symbolScoped) {
        return refuse(
          `${panelDef(focused.kind).mnemonic} shows every coin. Focus a coin panel or link this one first.`,
        );
      }
      workspaces.setSymbol(command.symbol);
      return done(command.symbol);
    }
    case 'help':
      ui.helpOpen = true;
      return done('HELP');
    case 'layout': {
      const problem = workspaces.openLayout(command.name);
      return problem ? refuse(problem) : done(`LAYOUT ${workspaces.active.name}`);
    }
    case 'link':
      workspaces.setLink(command.color);
      return done(command.color ? `LINK ${command.color.toUpperCase()}` : 'LINK NONE');
    case 'wallet': {
      workspaces.setKind('WALLET');
      const id = workspaces.active.focused;
      if (id !== null) workspaces.updateSettings(id, { address: command.address });
      return done(`WALLET ${command.address}`);
    }
    case 'split':
      workspaces.split(command.dir);
      return done(command.dir === 'row' ? 'SPLIT H' : 'SPLIT V');
    case 'close':
      return workspaces.close() ? done('CLOSE') : refuse('This workspace has no panel to close.');
    case 'new': {
      const problem = workspaces.create(command.template);
      return problem ? refuse(problem) : done(`NEW ${workspaces.active.name}`);
    }
    case 'add':
      workspaces.addPanel(command.kind, ui.splitDir(active.focused));
      return done(`ADD ${panelDef(command.kind).mnemonic}`);
    case 'catalog':
      ui.catalog = { query: command.query };
      return done('ADD: pick a function');
    case 'settings':
      ui.openSettings();
      return done('SETTINGS');
    case 'rename': {
      const problem = workspaces.rename(workspaces.activeId, command.name);
      return problem ? refuse(problem) : done(`RENAME ${workspaces.active.name}`);
    }
    case 'close-workspace': {
      const name = workspaces.active.name;
      const problem = workspaces.closeWorkspace();
      return problem ? refuse(problem) : done(`CLOSE WS ${name}. UNDO restores it for 10 seconds`);
    }
    case 'undo':
      return workspaces.undoClose() ? done('UNDO') : refuse('No closed workspace to restore.');
    case 'export':
      return done(`EXPORT ${exportWorkspaces(command.all)}`);
    case 'import':
      pickWorkspaceFile();
      return done('IMPORT: choose a file');
    case 'alert':
      return createAlert(command);
    case 'key':
      ui.keyPrompt = true;
      return done('KEY');
    case 'logout':
      auth.signOut('Signed out. The key was removed from this browser.');
      return done('LOGOUT');
  }
}

async function createAlert(command: Extract<Command, { type: 'alert' }>): Promise<RunResult> {
  try {
    const alert = await priceAlerts.create({
      coin: command.coin,
      price: command.price,
      ...(command.note === null ? {} : { note: command.note }),
    });
    const { word } = directionMark(alert.direction);
    return done(`ALERT ${alert.coin} ${word} ${levelText(alert.price)}`);
  } catch (error) {
    return refuse(explainPriceAlertError(error));
  }
}
