import { authenticate } from "../auth";
import {
  buildCacheKey,
  fetchUpstream,
  readCache,
  validateUrl,
  writeCache,
  type CacheScope,
  type ProxyNoun,
} from "../proxy";
import { sourcePolicy } from "../source-policy";
import { fail } from "../responses";
import type { AppContext } from "../types";

interface FetchBody {
  source?: unknown;
  url?: unknown;
}

const MAX_BYTES = 2 * 1024 * 1024;
const CACHE: CacheScope = {
  path: "/__taishan_fetch_cache",
  log: "taishan-fetch",
};
const NOUN: ProxyNoun = "source";
const ACCEPT =
  "text/html,application/xhtml+xml,application/json,text/plain,application/xml;q=0.9,*/*;q=0.1";
const LISTING_TTL_SECONDS = 300;
const CHAPTER_TTL_SECONDS = 3_600;

export async function fetchProxy(c: AppContext) {
  const session = await authenticate(c.req.raw, c.env);
  if (session instanceof Response) return session;

  let body: FetchBody;
  try {
    body = (await c.req.json()) as FetchBody;
  } catch {
    return fail(c, 400, "Expected a JSON fetch request");
  }
  const source = typeof body.source === "string" ? body.source.trim() : "";
  const rawUrl = typeof body.url === "string" ? body.url.trim() : "";
  if (!source || !rawUrl) return fail(c, 400, "A source and URL are required");

  const policy = sourcePolicy(source);
  if (!policy) {
    return fail(c, 403, "This source is not enabled on this proxy");
  }
  const { hosts, headers: sourceHeaders } = policy;

  let current: URL;
  try {
    current = new URL(rawUrl);
  } catch {
    return fail(c, 400, "The source URL is invalid");
  }

  try {
    validateUrl(current, hosts, NOUN);
  } catch (error) {
    return fail(c, 400, error instanceof Error ? error.message : "The source URL is invalid");
  }

  const cacheKey = buildCacheKey(c.req.url, CACHE, source, current.toString());
  const cached = await readCache(cacheKey, CACHE);
  if (cached) {
    return c.body(new TextDecoder().decode(cached.bytes), 200, {
      "Content-Type": "application/json",
      "Cache-Control": cached.headers.get("Cache-Control") ?? "public, max-age=300",
      "X-Taishan-Fetch-Cache": "hit",
    });
  }

  const result = await fetchUpstream(current, {
    noun: NOUN,
    log: CACHE.log,
    hosts,
    accept: ACCEPT,
    sourceHeaders,
    maxBytes: MAX_BYTES,
    tooLargeMessage: "The source response is too large",
    acceptsContentType: isTextLike,
  });
  if (!result.ok) return fail(c, result.status, result.message);

  const payload = {
    status: result.status,
    content_type: result.contentType,
    body: new TextDecoder().decode(result.bytes),
  };
  const ttl = cacheTtl(result.url);
  const cacheControl = `public, max-age=${ttl}`;
  await writeCache(
    cacheKey,
    JSON.stringify(payload),
    {
      "Content-Type": "application/json",
      "Cache-Control": cacheControl,
    },
    CACHE,
  );
  return c.json(payload, 200, {
    "Cache-Control": cacheControl,
    "X-Taishan-Fetch-Cache": "miss",
  });
}

function cacheTtl(url: URL): number {
  return /(?:chapter|read|view|episode|page)/i.test(url.pathname)
    ? CHAPTER_TTL_SECONDS
    : LISTING_TTL_SECONDS;
}

function isTextLike(contentType: string): boolean {
  return (
    contentType.startsWith("text/") ||
    contentType.includes("application/json") ||
    contentType.includes("application/xml") ||
    contentType.includes("application/xhtml+xml")
  );
}
