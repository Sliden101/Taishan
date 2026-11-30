import type { ContentfulStatusCode } from "hono/utils/http-status";

const MAX_REDIRECTS = 3;
const TIMEOUT_MS = 15_000;

const CACHE_VERSION = "v1";
const USER_AGENT = "Taishan/0.1 (+web source proxy)";

export type ProxyNoun = "source" | "cover";

/// Where a proxy keeps its per-colo Cache API entries and how it prefixes logs.
export interface CacheScope {
  path: string;
  log: string;
}

export interface CachedEntry {
  bytes: ArrayBuffer;
  headers: Headers;
}

export interface UpstreamOptions {
  noun: ProxyNoun;
  log: string;
  hosts: string[];
  accept: string;
  sourceHeaders: Record<string, string>;
  maxBytes: number;
  tooLargeMessage: string;
  acceptsContentType: (contentType: string) => boolean;
  cf?: RequestInit["cf"];
}

export type UpstreamResult =
  | {
      ok: true;
      bytes: ArrayBuffer;
      contentType: string;
      status: number;
      url: URL;
    }
  | { ok: false; status: ContentfulStatusCode; message: string };

export function buildCacheKey(
  requestUrl: string,
  scope: CacheScope,
  source: string,
  url: string,
): Request {
  const key = new URL(scope.path, requestUrl);
  key.searchParams.set("v", CACHE_VERSION);
  key.searchParams.set("source", source);
  key.searchParams.set("url", url);
  return new Request(key.toString(), { method: "GET" });
}

export async function readCache(
  key: Request,
  scope: CacheScope,
): Promise<CachedEntry | null> {
  try {
    const response = await caches.default.match(key);
    if (!response) return null;
    return {
      bytes: await response.arrayBuffer(),
      headers: response.headers,
    };
  } catch (error) {
    console.error(`${scope.log}-cache-read:`, error);
    return null;
  }
}

export async function writeCache(
  key: Request,
  body: BodyInit,
  headers: Record<string, string>,
  scope: CacheScope,
): Promise<void> {
  try {
    await caches.default.put(
      key,
      new Response(body, { status: 200, headers }),
    );
  } catch (error) {
    // A cache write failure must not fail a usable proxy response.
    console.error(`${scope.log}-cache-write:`, error);
  }
}

/// The single URL/host policy shared by both proxies: HTTPS only, no credentials, no
/// non-default ports, no localhost or IP literals, and the host must match the allowlist.
export function validateUrl(url: URL, hosts: string[], noun: ProxyNoun): void {
  const label = noun.charAt(0).toUpperCase() + noun.slice(1);
  if (url.protocol !== "https:") {
    throw new Error(`Only HTTPS ${noun} URLs are allowed`);
  }
  if (url.username || url.password) {
    throw new Error(`${label} URLs cannot carry credentials`);
  }
  if (url.port && url.port !== "443") {
    throw new Error(`${label} URLs must use the default port`);
  }
  const host = url.hostname.toLowerCase();
  if (
    host === "localhost" ||
    host.endsWith(".localhost") ||
    host === "0.0.0.0" ||
    host === "::1" ||
    isIpLiteral(host)
  ) {
    throw new Error(`Local and IP ${noun} hosts are not allowed`);
  }
  if (!hosts.some((rule) => hostMatches(host, rule))) {
    throw new Error(`The ${noun} host is not allowed`);
  }
}

function hostMatches(host: string, rule: string): boolean {
  const normalized = rule.trim().toLowerCase();
  if (!normalized) return false;
  if (normalized.startsWith("*.")) {
    const suffix = normalized.slice(1);
    return host.endsWith(suffix) && host !== normalized.slice(2);
  }
  return host === normalized;
}

function isIpLiteral(host: string): boolean {
  return /^\d{1,3}(\.\d{1,3}){3}$/.test(host) || host.includes(":");
}

/// Fetch an upstream URL following up to MAX_REDIRECTS manual redirects, re-validating
/// every hop, and return the size-limited response body or a proxy error.
export async function fetchUpstream(
  start: URL,
  options: UpstreamOptions,
): Promise<UpstreamResult> {
  let current = start;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), TIMEOUT_MS);
  try {
    for (let redirects = 0; redirects <= MAX_REDIRECTS; redirects++) {
      if (redirects > 0) validateUrl(current, options.hosts, options.noun);
      const response = await fetch(current.toString(), {
        method: "GET",
        redirect: "manual",
        signal: controller.signal,
        headers: {
          "User-Agent": USER_AGENT,
          Accept: options.accept,
          ...options.sourceHeaders,
        },
        ...(options.cf ? { cf: options.cf } : {}),
      });
      if (response.status >= 300 && response.status < 400) {
        const location = response.headers.get("location");
        if (!location) {
          return {
            ok: false,
            status: 502,
            message: `The ${options.noun} redirected without a target`,
          };
        }
        if (redirects === MAX_REDIRECTS) {
          return {
            ok: false,
            status: 502,
            message: `The ${options.noun} redirected too many times`,
          };
        }
        current = new URL(location, current);
        continue;
      }
      if (!response.ok) {
        return {
          ok: false,
          status: 502,
          message: `The ${options.noun} answered HTTP ${response.status}`,
        };
      }
      const contentType = (response.headers.get("content-type") ?? "").toLowerCase();
      if (!options.acceptsContentType(contentType)) {
        return {
          ok: false,
          status: 415,
          message: `The ${options.noun} returned an unsupported content type`,
        };
      }
      const declared = Number(response.headers.get("content-length") ?? "0");
      if (Number.isFinite(declared) && declared > options.maxBytes) {
        return { ok: false, status: 413, message: options.tooLargeMessage };
      }
      const bytes = await readLimitedBody(response, options.maxBytes);
      if (bytes === null) {
        return { ok: false, status: 413, message: options.tooLargeMessage };
      }
      return {
        ok: true,
        bytes,
        contentType,
        status: response.status,
        url: current,
      };
    }
    return {
      ok: false,
      status: 502,
      message: `The ${options.noun} redirected too many times`,
    };
  } catch (error) {
    const message = controller.signal.aborted
      ? `The ${options.noun} request timed out`
      : `The ${options.noun} request failed`;
    console.error(`${options.log}:`, error);
    return { ok: false, status: 502, message };
  } finally {
    clearTimeout(timer);
  }
}

async function readLimitedBody(
  response: Response,
  maxBytes: number,
): Promise<ArrayBuffer | null> {
  const reader = response.body?.getReader();
  if (!reader) {
    const buffer = await response.arrayBuffer();
    return buffer.byteLength > maxBytes ? null : buffer;
  }
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if (!value) continue;
    total += value.byteLength;
    if (total > maxBytes) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const merged = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return merged.buffer;
}
