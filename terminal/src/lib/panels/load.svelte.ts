import type { Component } from 'svelte';
import type { PanelProps, Settings } from './define';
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
        this.loaded = { ...this.loaded, [kind]: module.default as AnyPanelComponent };
        this.failed = { ...this.failed, [kind]: undefined };
      })
      .catch(() => {
        this.failed = {
          ...this.failed,
          [kind]: 'This function could not be loaded. Reload the page to try again.',
        };
      })
      .finally(() => this.#pending.delete(kind));
  }
}

export const panelComponents = new PanelComponents();
