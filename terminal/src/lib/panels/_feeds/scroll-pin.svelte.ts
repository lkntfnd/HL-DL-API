import { untrack } from 'svelte';

// Tracks whether the reader scrolled the panel body away from the top, so live inserts can wait.
export class ScrollPin {
  scrolled = $state(false);
  #container: HTMLElement | null = null;

  readonly attach = (node: HTMLElement) => {
    const container = node.closest<HTMLElement>('[id^="panel-body-"]');
    if (!container) return;
    this.#container = container;
    const onScroll = () => {
      this.scrolled = container.scrollTop > 8;
    };
    container.addEventListener('scroll', onScroll, { passive: true });
    onScroll();
    return () => {
      container.removeEventListener('scroll', onScroll);
      this.#container = null;
    };
  };

  toTop(): void {
    this.#container?.scrollTo({ top: 0 });
    this.scrolled = false;
  }
}

/** Splits a live list into what the reader saw before scrolling away and what arrived since. */
export class HeldList<T> {
  #held = $state.raw<ReadonlySet<string> | null>(null);
  readonly #source: () => readonly T[];
  readonly #key: (item: T) => string;
  readonly #pin: ScrollPin;

  constructor(source: () => readonly T[], key: (item: T) => string, pin: ScrollPin) {
    this.#source = source;
    this.#key = key;
    this.#pin = pin;
    $effect(() => {
      const scrolled = this.#pin.scrolled;
      untrack(() => {
        this.#held = scrolled ? (this.#held ?? new Set(this.#source().map(this.#key))) : null;
      });
    });
  }

  get shown(): readonly T[] {
    const held = this.#held;
    return held === null ? this.#source() : this.#source().filter((i) => held.has(this.#key(i)));
  }

  get fresh(): readonly T[] {
    const held = this.#held;
    return held === null ? [] : this.#source().filter((i) => !held.has(this.#key(i)));
  }

  release(): void {
    this.#held = null;
    this.#pin.toTop();
  }
}
