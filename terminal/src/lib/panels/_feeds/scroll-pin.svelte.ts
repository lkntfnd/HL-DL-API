import { untrack } from 'svelte';

// Tracks whether the reader scrolled the panel body away from the top, so live inserts can wait.
export class ScrollPin {
  scrolled = $state(false);
  #container: HTMLElement | null = null;
  readonly #scrollPad: string;

  /** `scrollPad` is the height of the sticky bar the list scrolls under, so focused rows stay visible. */
  constructor(scrollPad: string) {
    this.#scrollPad = scrollPad;
  }

  readonly attach = (node: HTMLElement) => {
    const container = node.closest<HTMLElement>('[id^="panel-body-"]');
    if (!container) return;
    this.#container = container;
    container.style.scrollPaddingTop = this.#scrollPad;
    const onScroll = () => {
      this.scrolled = container.scrollTop > 8;
    };
    container.addEventListener('scroll', onScroll, { passive: true });
    onScroll();
    return () => {
      container.removeEventListener('scroll', onScroll);
      container.style.scrollPaddingTop = '';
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

export const countLabel = (n: number, one: string, many: string): string =>
  `${n} new ${n === 1 ? one : many} above`;

/** Live-region text that speaks on first arrival, then at most once per `ms` while the count keeps rising. */
export class ThrottledAnnouncement {
  text = $state('');

  constructor(count: () => number, label: (n: number) => string, ms = 5000) {
    let timer: ReturnType<typeof setTimeout> | null = null;
    const stop = () => {
      if (timer !== null) clearTimeout(timer);
      timer = null;
    };
    $effect(() => {
      const n = count();
      untrack(() => {
        if (n === 0) {
          stop();
          this.text = '';
        } else if (this.text === '') {
          this.text = label(n);
        } else if (timer === null) {
          timer = setTimeout(() => {
            timer = null;
            const latest = count();
            this.text = latest > 0 ? label(latest) : '';
          }, ms);
        }
      });
    });
    $effect(() => stop);
  }
}
