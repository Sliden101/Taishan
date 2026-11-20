import { SELF } from "cloudflare:test";
import { afterEach, describe, expect, it, vi } from "vitest";

const base = "https://taishan.test";

describe("cover proxy", () => {
  it("rejects sources that are not configured", async () => {
    const response = await SELF.fetch(
      `${base}/api/cover?source=unknown&url=${encodeURIComponent("https://example.com/c.jpg")}`,
    );
    expect(response.status).toBe(403);
  });

  it("rejects non-HTTPS, local, and unlisted hosts before fetching", async () => {
    for (const url of [
      "http://cdn.asurascans.com/c.jpg",
      "https://127.0.0.1/c.jpg",
      "https://example.com/c.jpg",
    ]) {
      const response = await SELF.fetch(
        `${base}/api/cover?source=asurascans&url=${encodeURIComponent(url)}`,
      );
      expect(response.status, url).toBe(400);
    }
  });

  it("requires both a source and a URL", async () => {
    const missing = await SELF.fetch(`${base}/api/cover?source=asurascans`);
    expect(missing.status).toBe(400);
  });
});

describe("cover cache", () => {
  const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

  function imageResponse() {
    return new Response(png, {
      status: 200,
      headers: {
        "content-type": "image/png",
        "cache-control": "public, max-age=86400",
      },
    });
  }

  function unique(host = "cdn.asurascans.com") {
    return `https://${host}/${crypto.randomUUID()}.png`;
  }

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("serves a cached cover without fetching upstream twice", async () => {
    const upstream = unique();
    const fetchMock = vi.fn(async () => imageResponse());
    vi.stubGlobal("fetch", fetchMock);
    const request = (origin: string) =>
      SELF.fetch(
        `${base}/api/cover?source=asurascans&url=${encodeURIComponent(upstream)}`,
        { headers: { Origin: origin } },
      );

    const first = await request("https://taishan.barei.cc");
    expect(first.status).toBe(200);
    expect(new Uint8Array(await first.arrayBuffer())).toEqual(png);
    expect(first.headers.get("x-taishan-cover-cache")).toBe("miss");
    expect(fetchMock).toHaveBeenCalledTimes(1);

    const second = await request("http://localhost:8000");
    expect(second.status).toBe(200);
    expect(new Uint8Array(await second.arrayBuffer())).toEqual(png);
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(second.headers.get("x-taishan-cover-cache")).toBe("hit");
    expect(second.headers.get("access-control-allow-origin")).toBe(
      "http://localhost:8000",
    );
    expect(second.headers.get("cache-control")).toBe("public, max-age=604800");
  });

  it("separates cache entries by source and URL", async () => {
    const asura = unique();
    const novelhi = unique("img.novelhi.com");
    const fetchMock = vi.fn(async () => imageResponse());
    vi.stubGlobal("fetch", fetchMock);
    const request = (source: string, url: string) =>
      SELF.fetch(
        `${base}/api/cover?source=${source}&url=${encodeURIComponent(url)}`,
      );

    expect((await request("asurascans", asura)).status).toBe(200);
    expect((await request("asurascans", asura)).status).toBe(200);
    expect(fetchMock).toHaveBeenCalledTimes(1);

    expect((await request("novelhi", novelhi)).status).toBe(200);
    expect(fetchMock).toHaveBeenCalledTimes(2);

    const other = unique();
    expect((await request("asurascans", other)).status).toBe(200);
    expect(fetchMock).toHaveBeenCalledTimes(3);
  });

  it("sends the shared policy headers to a gated cover host", async () => {
    const upstream = unique("cdn.novelupdates.com");
    const fetchMock = vi.fn(
      async (_input: RequestInfo | URL, _init?: RequestInit) => imageResponse(),
    );
    vi.stubGlobal("fetch", fetchMock);
    const response = await SELF.fetch(
      `${base}/api/cover?source=asianhobbyist&url=${encodeURIComponent(upstream)}`,
    );
    expect(response.status).toBe(200);
    expect(fetchMock).toHaveBeenCalledWith(
      upstream,
      expect.objectContaining({
        headers: expect.objectContaining({
          Referer: "https://www.asianhobbyist.com/",
        }),
      }),
    );
  });

  it("does not cache upstream failures", async () => {
    const url = unique();
    let calls = 0;
    const fetchMock = vi.fn(async () => {
      calls += 1;
      return calls === 1
        ? new Response("nope", { status: 500 })
        : imageResponse();
    });
    vi.stubGlobal("fetch", fetchMock);
    const request = () =>
      SELF.fetch(
        `${base}/api/cover?source=asurascans&url=${encodeURIComponent(url)}`,
      );

    expect((await request()).status).toBe(502);
    expect((await request()).status).toBe(200);
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });


  it("answers a matching If-None-Match with 304", async () => {
    const upstream = unique();
    const fetchMock = vi.fn(async () => imageResponse());
    vi.stubGlobal("fetch", fetchMock);
    const request = (headers: Record<string, string> = {}) =>
      SELF.fetch(
        `${base}/api/cover?source=asurascans&url=${encodeURIComponent(upstream)}`,
        { headers },
      );

    const first = await request();
    expect(first.status).toBe(200);
    const etag = first.headers.get("etag");
    expect(etag).toBeTruthy();

    const second = await request({ "if-none-match": etag! });
    expect(second.status).toBe(304);
    expect(second.headers.get("etag")).toBe(etag);
    expect(second.headers.get("x-taishan-cover-cache")).toBe("hit");
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });
})
