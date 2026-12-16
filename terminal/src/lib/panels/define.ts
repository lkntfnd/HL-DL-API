import type { Component } from 'svelte';
import type { Topic } from '../api/stream.svelte';
import type { LinkColor } from '../state/links';

export type SettingValue = number | boolean | string | readonly string[];
export type Settings = { readonly [key: string]: SettingValue };

interface Option<V extends string> {
  value: V;
  label: string;
}

interface FieldBase {
  label: string;
  hidden?: boolean;
}

export type BoolField = FieldBase & { type: 'bool' };
export type NumberField = FieldBase & { type: 'number'; min: number; max: number; step: number };
export type FlagsField<O extends string = string> = FieldBase & {
  type: 'flags';
  options: readonly Option<O>[];
};
export type EnumField<V extends string = string> = FieldBase & {
  type: 'enum';
  options: readonly Option<V>[];
};
export type TextField = FieldBase & { type: 'text'; pattern: RegExp; placeholder: string };
export type AnyField = BoolField | NumberField | FlagsField | EnumField | TextField;

export type Field<V> = [V] extends [boolean]
  ? BoolField
  : [V] extends [number]
    ? NumberField
    : [V] extends [readonly (infer O extends string)[]]
      ? FlagsField<O>
      : [V] extends [string]
        ? string extends V
          ? TextField
          : EnumField<V>
        : never;

export type Fields<S extends Settings> = { readonly [K in keyof S]: Field<S[K]> };

export interface PanelInstanceOf<K extends string, S extends Settings> {
  id: string;
  kind: K;
  link: LinkColor | null;
  symbol: string | null;
  settings: S;
}

export interface PanelProps<K extends string, S extends Settings> {
  panel: PanelInstanceOf<K, S>;
  symbol: string | null;
  focused: boolean;
}

export interface PanelDef<K extends string, S extends Settings> {
  kind: K;
  mnemonic: string;
  title: string;
  symbolScoped: boolean;
  topics: readonly Topic[];
  defaultSettings: S;
  fields: Fields<S>;
  component: () => Promise<{ default: Component<PanelProps<K, S>> }>;
}

export function definePanel<const K extends string, S extends Settings>(
  def: PanelDef<K, S>,
): PanelDef<K, S> {
  return def;
}

const NO_SETTINGS = {} as const;

export function placeholderPanel<const K extends string>(def: {
  kind: K;
  title: string;
  symbolScoped: boolean;
  topics?: readonly Topic[];
}): PanelDef<K, typeof NO_SETTINGS> {
  return {
    kind: def.kind,
    mnemonic: def.kind,
    title: def.title,
    symbolScoped: def.symbolScoped,
    topics: def.topics ?? [],
    defaultSettings: NO_SETTINGS,
    fields: {},
    component: () => import('./Placeholder.svelte'),
  };
}
