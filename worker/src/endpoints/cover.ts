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

const MAX_BYTES = 8 * 1024 * 1024;
const CACHE: CacheScope = {
  path: "/__taishan_cover_cache",
  log: "taishan-cover",
};
const NOUN: ProxyNoun = "cover";
const ACCEPT = "image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8";
const CACHE_CONTROL = "public, max-age=604800";
const CACHE_STATUS = "X-Taishan-Cover-Cache";

export async function coverProxy(c: AppContext) {
  const source = (c.req.query("source") ?? "").trim();
  const rawUrl = (c.req.query("url") ?? "").trim();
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
    return fail(c, 400, "The cover URL is invalid");
  }

  try {
    validateUrl(current, hosts, NOUN);
  } catch (error) {
    return fail(c, 400, error instanceof Error ? error.message : "The cover URL is invalid");
  }

  const cacheKey = buildCacheKey(c.req.url, CACHE, source, current.toString());
  const cached = await readCache(cacheKey, CACHE);
  if (cached) {
    const contentType = cached.headers.get("Content-Type") ?? "image/*";
    const etag = cached.headers.get("ETag") ?? etagFor(cached.bytes);
    if (c.req.header("if-none-match") === etag) {
      return c.body(null, 304, {
        "Cache-Control": CACHE_CONTROL,
        ETag: etag,
        [CACHE_STATUS]: "hit",
      });
    }
    return c.body(cached.bytes, 200, {
      "Content-Type": contentType,
      "Cache-Control": CACHE_CONTROL,
      ETag: etag,
      [CACHE_STATUS]: "hit",
    });
  }

  const result = await fetchUpstream(current, {
    noun: NOUN,
    log: CACHE.log,
    hosts,
    accept: ACCEPT,
    sourceHeaders,
    maxBytes: MAX_BYTES,
    tooLargeMessage: "The cover is too large",
    acceptsContentType: (contentType) => contentType.startsWith("image/"),
    // Cloudflare's shared edge cache absorbs repeats across colos before they reach this
    // Worker; the per-colo Cache API below still serves the assembled response.
    cf: { cacheEverything: true, cacheTtl: 604800 },
  });
  if (!result.ok) return fail(c, result.status, result.message);

  const etag = etagFor(result.bytes);
  await writeCache(
    cacheKey,
    result.bytes,
    {
      "Content-Type": result.contentType,
      "Cache-Control": CACHE_CONTROL,
      ETag: etag,
    },
    CACHE,
  );
  return c.body(result.bytes, 200, {
    "Content-Type": result.contentType,
    "Cache-Control": CACHE_CONTROL,
    ETag: etag,
    [CACHE_STATUS]: "miss",
  });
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
