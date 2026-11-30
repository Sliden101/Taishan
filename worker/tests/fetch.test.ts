import { env, SELF } from "cloudflare:test";
import { afterEach, describe, expect, it, vi } from "vitest";

const base = "https://taishan.test";

async function post(path: string, body: unknown, token?: string) {
  return SELF.fetch(`${base}${path}`, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      ...(token ? { authorization: `Bearer ${token}` } : {}),
    },
    body: JSON.stringify(body),
  });
}

async function register(username: string) {
  const response = await post("/api/register", {
    username,
    salt: "d".repeat(32),
    verifier: "e".repeat(64),
    device: "proxy-test",
    progress: [],
  });
  expect(response.status).toBe(201);
  return (await response.json()) as { token: string };
}

describe("fetch proxy", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("requires a session", async () => {
    const response = await post("/api/fetch", {
      source: "asurascans",
      url: "https://api.asurascans.com/api/novel-series",
    });
    expect(response.status).toBe(401);
  });

  it("rejects sources that are not configured", async () => {
    const account = await register("proxynosource");
    const response = await post(
      "/api/fetch",
      { source: "unknown", url: "https://example.com/" },
      account.token,
    );
    expect(response.status).toBe(403);
  });

  it("rejects non-HTTPS and local URLs before fetching", async () => {
    const account = await register("proxybadurl");
    const http = await post(
      "/api/fetch",
      { source: "asurascans", url: "http://api.asurascans.com/api" },
      account.token,
    );
    expect(http.status).toBe(400);

    const local = await post(
      "/api/fetch",
      { source: "asurascans", url: "https://127.0.0.1/" },
      account.token,
    );
    expect(local.status).toBe(400);

    const unlisted = await post(
      "/api/fetch",
      { source: "asurascans", url: "https://example.com/" },
      account.token,
    );
    expect(unlisted.status).toBe(400);
  });


  it("caches a repeat chapter read without an upstream request", async () => {
    const account = await register("proxycache");
    const fetchMock = vi.fn(
      async () =>
        new Response("<html>chapter</html>", {
          status: 200,
          headers: { "content-type": "text/html" },
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const url = `https://api.asurascans.com/${crypto.randomUUID()}/chapter-1`;

    const first = await post("/api/fetch", { source: "asurascans", url }, account.token);
    expect(first.status).toBe(200);
    expect(first.headers.get("x-taishan-fetch-cache")).toBe("miss");
    const body = await first.json();

    const second = await post("/api/fetch", { source: "asurascans", url }, account.token);
    expect(second.status).toBe(200);
    expect(second.headers.get("x-taishan-fetch-cache")).toBe("hit");
    expect(await second.json()).toEqual(body);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it("sends the shared policy headers to a gated source host", async () => {
    const account = await register("proxyheaders");
    const fetchMock = vi.fn(
      async (_input: RequestInfo | URL, _init?: RequestInit) =>
        new Response("<html>series</html>", {
          status: 200,
          headers: { "content-type": "text/html" },
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const url = `https://www.asianhobbyist.com/${crypto.randomUUID()}/series`;

    const response = await post(
      "/api/fetch",
      { source: "asianhobbyist", url },
      account.token,
    );
    expect(response.status).toBe(200);
    expect(fetchMock).toHaveBeenCalledWith(
      url,
      expect.objectContaining({
        headers: expect.objectContaining({
          Referer: "https://www.asianhobbyist.com/",
        }),
      }),
    );
  });

  it("keys the cache by source and upstream URL", async () => {
    const account = await register("proxycachekey");
    const fetchMock = vi.fn(
      async () =>
        new Response("listing", {
          status: 200,
          headers: { "content-type": "text/plain" },
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const asura = `https://api.asurascans.com/${crypto.randomUUID()}/series`;
    const novelhi = `https://novelhi.com/${crypto.randomUUID()}/series`;

    expect(
      (await post("/api/fetch", { source: "asurascans", url: asura }, account.token)).status,
    ).toBe(200);
    expect(
      (await post("/api/fetch", { source: "novelhi", url: novelhi }, account.token)).status,
    ).toBe(200);
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });

  it("refuses a redirect to a host outside the allowlist", async () => {
    const account = await register("proxyredirect");
    const fetchMock = vi.fn(
      async () =>
        new Response(null, {
          status: 302,
          headers: { location: "https://example.com/steal" },
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const url = `https://api.asurascans.com/${crypto.randomUUID()}/redirect`;

    const response = await post(
      "/api/fetch",
      { source: "asurascans", url },
      account.token,
    );
    expect(response.status).toBe(502);
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(fetchMock).toHaveBeenCalledWith(
      url,
      expect.objectContaining({ redirect: "manual" }),
    );
  });

  it("revokes a fetch session as soon as the row is gone", async () => {
    const account = await register("proxycachetoken");
    const fetchMock = vi.fn(
      async () =>
        new Response("ok", {
          status: 200,
          headers: { "content-type": "text/plain" },
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const firstUrl = `https://api.asurascans.com/${crypto.randomUUID()}/a`;
    const secondUrl = `https://api.asurascans.com/${crypto.randomUUID()}/b`;
    expect(
      (await post("/api/fetch", { source: "asurascans", url: firstUrl }, account.token)).status,
    ).toBe(200);

    await env.DB.prepare("DELETE FROM sessions WHERE username = ?").bind("proxycachetoken").run();

    expect(
      (await post("/api/fetch", { source: "asurascans", url: secondUrl }, account.token)).status,
    ).toBe(401);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });
})
