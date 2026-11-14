import { SELF } from "cloudflare:test";
import { describe, expect, it } from "vitest";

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
});
