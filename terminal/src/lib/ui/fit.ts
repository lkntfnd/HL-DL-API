/**
 * Priority fitting for one-line rows (toolbars, title bars, readouts).
 *
 * Inside a row given `{@attach fit}`, an element with `data-fit="N"` is hidden whole from step N
 * on, and an element with `data-fit-alt="N"` (a compact stand-in) is shown only from step N on.
 * The row takes the lowest step at which neither it nor any `[data-fit-box]` inside it overflows,
 * so nothing is ever cut mid-glyph or drawn over a neighbour.
 */

export function fitStep(steps: readonly number[], overflowsAt: (step: number) => boolean): number {
  let chosen = 0;
  for (const step of [0, ...steps]) {
    chosen = step;
    if (!overflowsAt(step)) break;
  }
  return chosen;
}

export function stepsOf(values: Iterable<string | undefined>): number[] {
  const steps = new Set<number>();
  for (const v of values) {
    const n = Number(v);
    if (v !== undefined && v !== '' && Number.isFinite(n) && n > 0) steps.add(n);
  }
  return [...steps].sort((a, b) => a - b);
}

export function fit(node: HTMLElement): () => void {
  const apply = (step: number) => {
    for (const el of node.querySelectorAll<HTMLElement>('[data-fit]')) {
      const hide = step > 0 && Number(el.dataset['fit']) <= step;
      if (el.hasAttribute('data-fit-hidden') !== hide) el.toggleAttribute('data-fit-hidden', hide);
    }
    for (const el of node.querySelectorAll<HTMLElement>('[data-fit-alt]')) {
      const show = step > 0 && Number(el.dataset['fitAlt']) <= step;
      if (el.hasAttribute('data-fit-shown') !== show) el.toggleAttribute('data-fit-shown', show);
    }
  };
  const overflows = () =>
    [node, ...node.querySelectorAll<HTMLElement>('[data-fit-box]')].some(
      (el) => el.scrollWidth > el.clientWidth,
    );
  const run = () => {
    const marked = node.querySelectorAll<HTMLElement>('[data-fit], [data-fit-alt]');
    const steps = stepsOf([...marked].map((el) => el.dataset['fit'] ?? el.dataset['fitAlt']));
    fitStep(steps, (step) => {
      apply(step);
      return overflows();
    });
  };

  const sizes = new ResizeObserver(run);
  sizes.observe(node);
  const content = new MutationObserver(run);
  content.observe(node, {
    childList: true,
    characterData: true,
    subtree: true,
    attributeFilter: ['data-fit', 'data-fit-alt'],
  });
  let live = true;
  void document.fonts?.ready.then(() => live && run());
  run();
  return () => {
    live = false;
    sizes.disconnect();
    content.disconnect();
  };
}
