import { fail } from "../responses";
import type { AppContext } from "../types";

const MAX_BYTES = 8 * 1024 * 1024;
const MAX_REDIRECTS = 3;
const TIMEOUT_MS = 15_000;
const CACHE_PATH = "/__taishan_cover_cache";
const CACHE_VERSION = "v1";
const CACHE_CONTROL = "public, max-age=604800";
const CACHE_STATUS = "X-Taishan-Cover-Cache";

export async function coverProxy(c: AppContext) {
  const source = (c.req.query("source") ?? "").trim();
  const rawUrl = (c.req.query("url") ?? "").trim();
  if (!source || !rawUrl) return fail(c, 400, "A source and URL are required");

  const allowed = parseHosts(c.env.SOURCE_HOSTS);
  const hosts = allowed[source];
  const sourceHeaders = parseHeaders(c.env.SOURCE_HEADERS)[source] ?? {};
  if (!hosts || hosts.length === 0) {
    return fail(c, 403, "This source is not enabled on this proxy");
  }

  let current: URL;
  try {
    current = new URL(rawUrl);
  } catch {
    return fail(c, 400, "The cover URL is invalid");
  }

  try {
    validateUrl(current, hosts);
  } catch (error) {
    return fail(c, 400, error instanceof Error ? error.message : "The cover URL is invalid");
  }

  const cacheKey = coverCacheKey(c.req.url, source, current.toString());
  const cached = await cachedCover(cacheKey);
  if (cached) {
    const etag = cached.etag ?? etagFor(cached.bytes);
    if (c.req.header("if-none-match") === etag) {
      return c.body(null, 304, {
        "Cache-Control": CACHE_CONTROL,
        ETag: etag,
        [CACHE_STATUS]: "hit",
      });
    }
    return c.body(cached.bytes, 200, {
      ...cached.headers,
      ETag: etag,
      [CACHE_STATUS]: "hit",
    });
  }

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), TIMEOUT_MS);
  try {
    for (let redirects = 0; redirects <= MAX_REDIRECTS; redirects++) {
      if (redirects > 0) validateUrl(current, hosts);
      const response = await fetch(current.toString(), {
        method: "GET",
        redirect: "manual",
        signal: controller.signal,
        headers: {
          "User-Agent": "Taishan/0.1 (+web source proxy)",
          Accept: "image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8",
          ...sourceHeaders,
        },
        // Cloudflare's shared edge cache absorbs repeats across colos before they reach this
        // Worker; the per-colo Cache API below still serves the assembled response.
        cf: { cacheEverything: true, cacheTtl: 604800 },
      });
      if (response.status >= 300 && response.status < 400) {
        const location = response.headers.get("location");
        if (!location) return fail(c, 502, "The cover redirected without a target");
        if (redirects === MAX_REDIRECTS) return fail(c, 502, "The cover redirected too many times");
        current = new URL(location, current);
        continue;
      }
      if (!response.ok) {
        return fail(c, 502, `The cover answered HTTP ${response.status}`);
      }
      const contentType = (response.headers.get("content-type") ?? "").toLowerCase();
      if (!contentType.startsWith("image/")) {
        return fail(c, 415, "The cover returned an unsupported content type");
      }
      const declared = Number(response.headers.get("content-length") ?? "0");
      if (Number.isFinite(declared) && declared > MAX_BYTES) {
        return fail(c, 413, "The cover is too large");
      }
      const bytes = await readBytes(response);
      if (bytes === null) return fail(c, 413, "The cover is too large");
      const etag = etagFor(bytes);
      const headers = {
        "Content-Type": contentType,
        "Cache-Control": CACHE_CONTROL,
        ETag: etag,
        [CACHE_STATUS]: "miss",
      };
      await storeCover(cacheKey, bytes, contentType, etag);
      return c.body(bytes, 200, headers);
    }
    return fail(c, 502, "The cover redirected too many times");
  } catch (error) {
    const message = controller.signal.aborted
      ? "The cover request timed out"
      : "The cover request failed";
    console.error("taishan-cover:", error);
    return fail(c, 502, message);
  } finally {
    clearTimeout(timer);
  }
}

function coverCacheKey(requestUrl: string, source: string, url: string): Request {
  const key = new URL(CACHE_PATH, requestUrl);
  key.searchParams.set("v", CACHE_VERSION);
  key.searchParams.set("source", source);
  key.searchParams.set("url", url);
  return new Request(key.toString(), { method: "GET" });
}

async function cachedCover(
  key: Request,
): Promise<{
  bytes: ArrayBuffer;
  etag: string | null;
  headers: Record<string, string>;
} | null> {
  try {
    const response = await caches.default.match(key);
    if (!response) return null;
    return {
      bytes: await response.arrayBuffer(),
      etag: response.headers.get("ETag"),
      headers: {
        "Content-Type": response.headers.get("Content-Type") ?? "image/*",
        "Cache-Control": CACHE_CONTROL,
      },
    };
  } catch (error) {
    console.error("taishan-cover-cache-read:", error);
    return null;
  }
}

async function storeCover(
  key: Request,
  bytes: ArrayBuffer,
  contentType: string,
  etag: string,
): Promise<void> {
  try {
    await caches.default.put(
      key,
      new Response(bytes, {
        status: 200,
        headers: {
          "Content-Type": contentType,
          "Cache-Control": CACHE_CONTROL,
          ETag: etag,
        },
      }),
    );
  } catch (error) {
    // A cache write failure must not fail a usable cover response.
    console.error("taishan-cover-cache-write:", error);
  }
}

/// A cheap, stable validator for a cached image. The bytes are already in memory, so this costs
/// one pass and stays deterministic across isolates.
function etagFor(bytes: ArrayBuffer): string {
  const data = new Uint8Array(bytes);
  let hash = 0x811c9dc5;
  for (let i = 0; i < data.length; i += 1) {
    hash ^= data[i];
    hash = Math.imul(hash, 0x01000193);
  }
  return `"taishan-${(hash >>> 0).toString(16).padStart(8, "0")}-${data.length}"`;
}

async function readBytes(response: Response): Promise<ArrayBuffer | null> {
  const reader = response.body?.getReader();
  if (!reader) {
    const buffer = await response.arrayBuffer();
    return buffer.byteLength > MAX_BYTES ? null : buffer;
  }
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if (!value) continue;
    total += value.byteLength;
    if (total > MAX_BYTES) {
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

function parseHosts(raw: string | undefined): Record<string, string[]> {
  if (!raw) return {};
  try {
    const value = JSON.parse(raw) as unknown;
    if (!value || typeof value !== "object" || Array.isArray(value)) return {};
    const out: Record<string, string[]> = {};
    for (const [source, hosts] of Object.entries(value)) {
      if (Array.isArray(hosts)) {
        out[source] = hosts.filter((host): host is string => typeof host === "string");
      }
    }
    return out;
  } catch {
    return {};
  }
}

function parseHeaders(raw: string | undefined): Record<string, Record<string, string>> {
  if (!raw) return {};
  try {
    const value = JSON.parse(raw) as unknown;
    if (!value || typeof value !== "object" || Array.isArray(value)) return {};
    const out: Record<string, Record<string, string>> = {};
    for (const [source, headers] of Object.entries(value)) {
      if (!headers || typeof headers !== "object" || Array.isArray(headers)) continue;
      const clean: Record<string, string> = {};
      for (const [key, header] of Object.entries(headers)) {
        if (typeof header === "string") clean[key] = header;
      }
      out[source] = clean;
    }
    return out;
  } catch {
    return {};
  }
}

function validateUrl(url: URL, hosts: string[]): void {
  if (url.protocol !== "https:") throw new Error("Only HTTPS cover URLs are allowed");
  if (url.username || url.password) throw new Error("Cover URLs cannot carry credentials");
  if (url.port && url.port !== "443") throw new Error("Cover URLs must use the default port");
  const host = url.hostname.toLowerCase();
  if (
    host === "localhost" ||
    host.endsWith(".localhost") ||
    host === "0.0.0.0" ||
    host === "::1" ||
    isIpLiteral(host)
  ) {
    throw new Error("Local and IP cover hosts are not allowed");
  }
  if (!hosts.some((rule) => hostMatches(host, rule))) {
    throw new Error("The cover host is not allowed");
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
