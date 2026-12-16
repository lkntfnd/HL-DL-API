export const EMPTY_BAND = 'No tracked positions in this band.';

/** A short status line that clears itself. */
export class Notice {
  text = $state('');
  #timer: ReturnType<typeof setTimeout> | undefined;

  show(text: string, ms = 4000): void {
    clearTimeout(this.#timer);
    this.text = text;
    this.#timer = setTimeout(() => (this.text = ''), ms);
  }

  clear(): void {
    clearTimeout(this.#timer);
    this.text = '';
  }
}
