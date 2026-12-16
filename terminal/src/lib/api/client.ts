import type { components, paths } from './schema';

type GetOp<P extends keyof paths> = paths[P]['get'];

export type JsonPath = {
  [P in keyof paths]: GetOp<P> extends {
    responses: { 200: { content: { 'application/json': unknown } } };
  }
    ? P
    : never;
}[keyof paths];

export type JsonOf<P extends JsonPath> =
  GetOp<P> extends { responses: { 200: { content: { 'application/json': infer J } } } } ? J : never;

type PathParams<P extends JsonPath> =
  GetOp<P> extends { parameters: { path: infer X } } ? X : never;
type QueryParams<P extends JsonPath> =
  GetOp<P> extends { parameters: { query?: infer Q } } ? NonNullable<Q> : never;

export type RequestArgs<P extends JsonPath> = ([PathParams<P>] extends [never]
  ? { path?: never }
  : { path: PathParams<P> }) &
  ([QueryParams<P>] extends [never] ? { query?: never } : { query?: QueryParams<P> });

export type ServerErrorCode = components['schemas']['Error']['code'];
export type ErrorCode = ServerErrorCode | 'network' | 'timeout' | 'bad_response' | 'unknown';
export type ErrorKind = 'http' | 'network' | 'timeout';

export class ApiError extends Error {
  override readonly name = 'ApiError';
  constructor(
    readonly kind: ErrorKind,
    readonly status: number,
    readonly code: ErrorCode,
    message: string,
    readonly retryAfterMs: number | null,
  ) {
    super(message);
  }
}

export function isAbort(e: unknown): boolean {
  return e instanceof DOMException && e.name === 'AbortError';
}

type QueryValue = string | number | boolean | readonly string[] | undefined | null;

export function buildUrl(template: string, args: { path?: object; query?: object } = {}): string {
  const pathParams = (args.path ?? {}) as Record<string, string | number>;
  const path = template.replace(/\{(\w+)\}/g, (_, name: string) => {
    const value = pathParams[name];
    if (value === undefined) throw new Error(`missing path parameter ${name} for ${template}`);
    return encodeURIComponent(String(value));
  });
  const query = (args.query ?? {}) as Record<string, QueryValue>;
  const parts = Object.keys(query)
    .sort()
    .flatMap((key) => {
      const value = query[key];
      if (value === undefined || value === null) return [];
      const text = Array.isArray(value) ? value.join(',') : String(value);
      return [`${encodeURIComponent(key)}=${encodeURIComponent(text)}`];
    });
  return parts.length === 0 ? path : `${path}?${parts.join('&')}`;
}

export function parseRetryAfter(header: string | null, now = Date.now()): number | null {
  if (header === null || header.trim() === '') return null;
  const seconds = Number(header);
  if (Number.isFinite(seconds)) return Math.max(0, seconds * 1000);
  const date = Date.parse(header);
  return Number.isNaN(date) ? null : Math.max(0, date - now);
}

let apiKey: string | null = null;
const unauthorizedListeners = new Set<(error: ApiError) => void>();

export function setApiKey(key: string | null): void {
  apiKey = key;
}

export function onUnauthorized(listener: (error: ApiError) => void): () => void {
  unauthorizedListeners.add(listener);
  return () => unauthorizedListeners.delete(listener);
}

export function authHeaders(key: string | null = apiKey): Record<string, string> {
  return key === null ? {} : { 'X-API-Key': key };
}

export async function errorFromResponse(response: Response): Promise<ApiError> {
  const retryAfterMs = parseRetryAfter(response.headers.get('Retry-After'));
  let code: ErrorCode = 'unknown';
  let message = `HTTP ${response.status}`;
  try {
    const body: unknown = await response.json();
    if (typeof body === 'object' && body !== null) {
      const { error, code: bodyCode } = body as Record<string, unknown>;
      if (typeof bodyCode === 'string') code = bodyCode as ServerErrorCode;
      if (typeof error === 'string') message = error;
    }
  } catch {
    // Non-JSON error bodies keep the status-only message.
  }
  return new ApiError('http', response.status, code, message, retryAfterMs);
}

export function notifyUnauthorized(error: ApiError): void {
  for (const listener of unauthorizedListeners) listener(error);
}

export interface FetchOptions {
  signal?: AbortSignal;
  timeoutMs?: number;
  apiKey?: string;
}

const DEFAULT_TIMEOUT_MS = 15_000;

export async function fetchJson(url: string, options: FetchOptions = {}): Promise<unknown> {
  const timeout = AbortSignal.timeout(options.timeoutMs ?? DEFAULT_TIMEOUT_MS);
  const signal = options.signal ? AbortSignal.any([options.signal, timeout]) : timeout;
  const usingSessionKey = options.apiKey === undefined;
  let response: Response;
  try {
    response = await fetch(url, {
      headers: { Accept: 'application/json', ...authHeaders(options.apiKey ?? apiKey) },
      signal,
      credentials: 'omit',
    });
  } catch (e) {
    if (options.signal?.aborted) throw e;
    if (timeout.aborted) {
      throw new ApiError('timeout', 0, 'timeout', 'The server did not answer in time.', null);
    }
    throw new ApiError('network', 0, 'network', 'The server could not be reached.', null);
  }
  if (!response.ok) {
    const error = await errorFromResponse(response);
    if (response.status === 401 && usingSessionKey) notifyUnauthorized(error);
    throw error;
  }
  try {
    return await response.json();
  } catch (e) {
    if (options.signal?.aborted) throw e;
    throw new ApiError('http', response.status, 'bad_response', 'The response was not JSON.', null);
  }
}

export function get<P extends JsonPath>(
  path: P,
  args: RequestArgs<P>,
  options: FetchOptions = {},
): Promise<JsonOf<P>> {
  return fetchJson(buildUrl(path, args as { path?: object; query?: object }), options) as Promise<
    JsonOf<P>
  >;
}
