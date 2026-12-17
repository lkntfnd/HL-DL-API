import type { Component } from 'svelte';
import type { PanelProps, Settings } from './define';
import { RELOAD_KEY, reloadOnce } from './reload-once';
import { panelDef, type PanelKind } from './registry';

type AnyPanelComponent = Component<PanelProps<string, Settings>>;

class PanelComponents {
  loaded = $state.raw<Partial<Record<PanelKind, AnyPanelComponent>>>({});
  failed = $state.raw<Partial<Record<PanelKind, string>>>({});
  #pending = new Set<PanelKind>();

  ensure(kind: PanelKind): void {
    if (this.loaded[kind] || this.#pending.has(kind)) return;
    this.#pending.add(kind);
    panelDef(kind)
      .component()
      .then((module) => {
        try {
          window.sessionStorage.removeItem(RELOAD_KEY);
        } catch {
          /* storage unavailable */
        }
        this.loaded = { ...this.loaded, [kind]: module.default as AnyPanelComponent };
        this.failed = { ...this.failed, [kind]: undefined };
      })
      .catch(() => {
        if (reloadOnce(window.sessionStorage, () => window.location.reload())) return;
        this.failed = {
          ...this.failed,
          [kind]: 'This function could not be loaded. Reload the page to try again.',
        };
      })
      .finally(() => this.#pending.delete(kind));
  }
}

export const panelComponents = new PanelComponents();
