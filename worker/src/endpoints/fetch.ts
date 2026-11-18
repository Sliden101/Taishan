import { hashToken } from "../auth";
import { fail } from "../responses";
import type { AppContext } from "../types";

interface SessionRow {
  username: string;
}

interface FetchBody {
  source?: unknown;
  url?: unknown;
}

const MAX_BYTES = 2 * 1024 * 1024;
const MAX_REDIRECTS = 3;
const TIMEOUT_MS = 15_000;
const CACHE_PATH = "/__taishan_fetch_cache";
const CACHE_VERSION = "v1";
const LISTING_TTL_SECONDS = 300;
const CHAPTER_TTL_SECONDS = 3_600;
const TOKEN_TTL_MS = 30_000;
const TOKEN_CACHE_MAX = 256;
const TOKEN_CACHE = new Map<string, { username: string; at: number }>();

export async function fetchProxy(c: AppContext) {
  const header = c.req.header("authorization") ?? "";
  const token = header.startsWith("Bearer ") ? header.slice(7) : "";
  if (!token) return fail(c, 401, "Sign in to use web sources");
  const tokenHash = await hashToken(token);
  const cachedToken = TOKEN_CACHE.get(tokenHash);
  let session: SessionRow | null = null;
  if (cachedToken && Date.now() - cachedToken.at < TOKEN_TTL_MS) {
    session = { username: cachedToken.username };
  } else {
    session = await c.env.DB.prepare(
      `SELECT username FROM sessions WHERE token_hash = ?`,
    )
      .bind(tokenHash)
      .first<SessionRow>();
    if (session) {
      TOKEN_CACHE.set(tokenHash, { username: session.username, at: Date.now() });
      while (TOKEN_CACHE.size > TOKEN_CACHE_MAX) {
        const oldest = TOKEN_CACHE.keys().next().value;
        if (oldest === undefined) break;
        TOKEN_CACHE.delete(oldest);
      }
    }
  }
  if (!session) return fail(c, 401, "This session has expired; sign in again");

  let body: FetchBody;
  try {
    body = (await c.req.json()) as FetchBody;
  } catch {
    return fail(c, 400, "Expected a JSON fetch request");
  }
  const source = typeof body.source === "string" ? body.source.trim() : "";
  const rawUrl = typeof body.url === "string" ? body.url.trim() : "";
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
    return fail(c, 400, "The source URL is invalid");
  }

  try {
    validateUrl(current, hosts);
  } catch (error) {
    return fail(c, 400, error instanceof Error ? error.message : "The source URL is invalid");
  }

  const cacheKey = fetchCacheKey(c.req.url, source, current.toString());
  const cached = await cachedFetch(cacheKey);
  if (cached) {
    return c.body(cached.body, 200, {
      "Content-Type": "application/json",
      "Cache-Control": cached.cacheControl,
      "X-Taishan-Fetch-Cache": "hit",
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
          Accept: "text/html,application/xhtml+xml,application/json,text/plain,application/xml;q=0.9,*/*;q=0.1",
          ...sourceHeaders,
        },
      });
      if (response.status >= 300 && response.status < 400) {
        const location = response.headers.get("location");
        if (!location) return fail(c, 502, "The source redirected without a target");
        if (redirects === MAX_REDIRECTS) return fail(c, 502, "The source redirected too many times");
        current = new URL(location, current);
        continue;
      }
      if (!response.ok) {
        return fail(c, 502, `The source answered HTTP ${response.status}`);
      }
      const contentType = (response.headers.get("content-type") ?? "").toLowerCase();
      if (!isTextLike(contentType)) {
        return fail(c, 415, "The source returned an unsupported content type");
      }
      const declared = Number(response.headers.get("content-length") ?? "0");
      if (Number.isFinite(declared) && declared > MAX_BYTES) {
        return fail(c, 413, "The source response is too large");
      }
      const text = await readText(response);
      if (text === null) {
        return fail(c, 413, "The source response is too large");
      }
      const payload = { status: response.status, content_type: contentType, body: text };
      const ttl = cacheTtl(current);
      const cacheControl = `public, max-age=${ttl}`;
      await storeFetch(cacheKey, JSON.stringify(payload), cacheControl);
      return c.json(payload, 200, {
        "Cache-Control": cacheControl,
        "X-Taishan-Fetch-Cache": "miss",
      });
    }
    return fail(c, 502, "The source redirected too many times");
  } catch (error) {
    const message = controller.signal.aborted
      ? "The source request timed out"
      : "The source request failed";
    console.error("taishan-fetch:", error);
    return fail(c, 502, message);
  } finally {
    clearTimeout(timer);
  }
}

function fetchCacheKey(requestUrl: string, source: string, url: string): Request {
  const key = new URL(CACHE_PATH, requestUrl);
  key.searchParams.set("v", CACHE_VERSION);
  key.searchParams.set("source", source);
  key.searchParams.set("url", url);
  return new Request(key.toString(), { method: "GET" });
}

function cacheTtl(url: URL): number {
  return /(?:chapter|read|view|episode|page)/i.test(url.pathname)
    ? CHAPTER_TTL_SECONDS
    : LISTING_TTL_SECONDS;
}

async function cachedFetch(
  key: Request,
): Promise<{ body: string; cacheControl: string } | null> {
  try {
    const response = await caches.default.match(key);
    if (!response) return null;
    return {
      body: await response.text(),
      cacheControl: response.headers.get("Cache-Control") ?? "public, max-age=300",
    };
  } catch (error) {
    console.error("taishan-fetch-cache-read:", error);
    return null;
  }
}

async function storeFetch(key: Request, body: string, cacheControl: string): Promise<void> {
  try {
    await caches.default.put(
      key,
      new Response(body, {
        status: 200,
        headers: {
          "Content-Type": "application/json",
          "Cache-Control": cacheControl,
        },
      }),
    );
  } catch (error) {
    // A cache write failure must not fail a usable source response.
    console.error("taishan-fetch-cache-write:", error);
  }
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
  if (url.protocol !== "https:") throw new Error("Only HTTPS source URLs are allowed");
  if (url.username || url.password) throw new Error("Source URLs cannot carry credentials");
  if (url.port && url.port !== "443") throw new Error("Source URLs must use the default port");
  const host = url.hostname.toLowerCase();
  if (
    host === "localhost" ||
    host.endsWith(".localhost") ||
    host === "0.0.0.0" ||
    host === "::1" ||
    isIpLiteral(host)
  ) {
    throw new Error("Local and IP source hosts are not allowed");
  }
  if (!hosts.some((rule) => hostMatches(host, rule))) {
    throw new Error("The source host is not allowed");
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

async function readText(response: Response): Promise<string | null> {
  const reader = response.body?.getReader();
  if (!reader) {
    const buffer = await response.arrayBuffer();
    if (buffer.byteLength > MAX_BYTES) return null;
    return new TextDecoder().decode(buffer);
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
  return new TextDecoder().decode(merged);
}

function isTextLike(contentType: string): boolean {
  return (
    contentType.startsWith("text/") ||
    contentType.includes("application/json") ||
    contentType.includes("application/xml") ||
    contentType.includes("application/xhtml+xml")
  );
}
