class Flashes {
  seq = $state<Record<string, number>>({});
}

export const flashes = new Flashes();

export function flashLinked(coin: string): void {
  flashes.seq[coin] = (flashes.seq[coin] ?? 0) + 1;
}
