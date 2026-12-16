export const DISABLED_MESSAGE =
  'Alerts are off on this server. They are configured on the server with HLDL_ALERTS_FILE. See crates/hldl-alerts/README.md for the rules and channels format.';

export function isDisabled(body: { enabled?: boolean } | null | undefined): boolean {
  return body?.enabled === false;
}

const URL_RE = /\b[a-z][a-z0-9+.-]*:\/\/\S+|\bwww\.\S+/gi;
const SECRET_RE = /\b\d{6,}:[A-Za-z0-9_-]{20,}|\b(?!0x)[A-Za-z0-9_-]{32,}\b/g;

export function redact(text: string): string {
  return text.replace(URL_RE, '[link removed]').replace(SECRET_RE, '[secret removed]');
}

export function oneLine(text: string): string {
  return redact(text)
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l !== '')
    .join(' | ');
}

export function kindLabel(kind: string): string {
  return redact(kind).toUpperCase().replaceAll('_', ' ');
}

export function cooldown(secs: number): string {
  if (!Number.isFinite(secs) || secs <= 0) return 'NONE';
  if (secs % 3600 === 0) return `${secs / 3600}h`;
  if (secs % 60 === 0) return `${secs / 60}m`;
  return `${secs}s`;
}

export function channelList(channels: readonly string[]): string {
  return channels.length === 0 ? '--' : channels.map(redact).join(', ');
}
