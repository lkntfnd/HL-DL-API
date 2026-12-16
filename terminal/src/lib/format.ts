export const MISSING = '--';
const MINUS = '−';

const fixedFormats = new Map<number, Intl.NumberFormat>();
function fixed(value: number, decimals: number): string {
  let format = fixedFormats.get(decimals);
  if (!format) {
    format = new Intl.NumberFormat('en-US', {
      minimumFractionDigits: decimals,
      maximumFractionDigits: decimals,
    });
    fixedFormats.set(decimals, format);
  }
  return format.format(value);
}

function finite(value: number | null | undefined): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

function sign(value: number, rounded: string): string {
  if (/^[0.,]*$/.test(rounded)) return '';
  return value < 0 ? MINUS : '+';
}

const UNITS: readonly [number, string][] = [
  [1e12, 'T'],
  [1e9, 'B'],
  [1e6, 'M'],
  [1e3, 'K'],
];

function compact(abs: number): string {
  for (const [size, unit] of UNITS) {
    if (abs >= size * 0.9995) {
      const scaled = abs / size;
      const decimals = scaled >= 100 ? 0 : scaled >= 10 ? 1 : 2;
      return `${fixed(scaled, decimals)}${unit}`;
    }
  }
  return fixed(abs, abs >= 100 ? 0 : abs >= 1 ? 2 : abs === 0 ? 0 : 2);
}

export function usd(value: number | null | undefined): string {
  if (!finite(value)) return MISSING;
  const body = compact(Math.abs(value));
  return `${value < 0 && body !== '0' ? MINUS : ''}$${body}`;
}

export function signedUsd(value: number | null | undefined): string {
  if (!finite(value)) return MISSING;
  const body = compact(Math.abs(value));
  return `${sign(value, body)}$${body}`;
}

export function signedPercent(value: number | null | undefined, decimals = 2): string {
  if (!finite(value)) return MISSING;
  const body = fixed(Math.abs(value), decimals);
  return `${sign(value, body)}${body}%`;
}

export function fundingRate(hourlyFraction: number | null | undefined): string {
  if (!finite(hourlyFraction)) return MISSING;
  return signedPercent(hourlyFraction * 100, 4);
}

export function priceDecimals(value: number): number {
  const abs = Math.abs(value);
  if (abs === 0) return 2;
  if (abs >= 1) return Math.min(6, Math.max(0, 5 - (Math.floor(Math.log10(abs)) + 1)));
  return Math.min(8, 4 - Math.floor(Math.log10(abs)));
}

export function price(value: number | null | undefined): string {
  if (!finite(value)) return MISSING;
  const body = fixed(Math.abs(value), priceDecimals(value));
  return value < 0 ? `${MINUS}${body}` : body;
}

export function size(value: number | null | undefined): string {
  if (!finite(value)) return MISSING;
  const abs = Math.abs(value);
  const body = abs >= 100_000 ? compact(abs) : fixed(abs, abs >= 1000 ? 0 : abs >= 1 ? 2 : 4);
  return value < 0 ? `${MINUS}${body}` : body;
}

export function signedSize(value: number | null | undefined): string {
  if (!finite(value)) return MISSING;
  const body = size(Math.abs(value));
  return `${sign(value, body)}${body}`;
}

const pad = (n: number) => String(n).padStart(2, '0');

export function utcTime(ms: number | null | undefined): string {
  if (!finite(ms)) return MISSING;
  const d = new Date(ms);
  return `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}:${pad(d.getUTCSeconds())}`;
}

export function utcDateTime(ms: number | null | undefined): string {
  if (!finite(ms)) return MISSING;
  const d = new Date(ms);
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ${utcTime(ms)}`;
}

export function age(ms: number | null | undefined, now: number): string {
  if (!finite(ms)) return MISSING;
  const secs = Math.max(0, Math.floor((now - ms) / 1000));
  if (secs < 60) return `${secs}s`;
  const mins = Math.floor(secs / 60);
  if (mins < 60) return `${mins}m`;
  const hours = Math.floor(mins / 60);
  if (hours < 48) return `${hours}h`;
  return `${Math.floor(hours / 24)}d`;
}

export function direction(value: number | null | undefined): 'up' | 'down' | 'flat' {
  if (!finite(value) || value === 0) return 'flat';
  return value > 0 ? 'up' : 'down';
}
