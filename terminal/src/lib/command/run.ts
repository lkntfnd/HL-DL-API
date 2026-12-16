import { panelDef } from '../panels/registry';
import { ui } from '../shell/ui.svelte';
import { auth } from '../state/auth.svelte';
import { workspaces } from '../state/workspaces.svelte';
import type { Command } from './parse';

export interface RunResult {
  ok: boolean;
  message: string;
}

const done = (message: string): RunResult => ({ ok: true, message });
const refuse = (message: string): RunResult => ({ ok: false, message });

export function runCommand(command: Command): RunResult {
  const focused = workspaces.active.panels[workspaces.active.focused];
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
    case 'wallet':
      workspaces.setKind('WALLET');
      workspaces.updateSettings(workspaces.active.focused, { address: command.address });
      return done(`WALLET ${command.address}`);
    case 'split':
      workspaces.split(command.dir);
      return done(command.dir === 'row' ? 'SPLIT H' : 'SPLIT V');
    case 'close':
      return workspaces.close()
        ? done('CLOSE')
        : refuse('The last panel of a workspace stays open.');
    case 'key':
      ui.keyPrompt = true;
      return done('KEY');
    case 'logout':
      auth.signOut('Signed out. The key was removed from this browser.');
      return done('LOGOUT');
  }
}
