import { env, SELF } from "cloudflare:test";
import { describe, expect, it } from "vitest";

const base = "https://taishan.test";
const SALT = "d".repeat(32);
const VERIFIER = "e".repeat(64);
const BODY_LIMIT_MESSAGE = "Request body must be 256 KiB or smaller";

async function call(
  method: string,
  path: string,
  body?: unknown,
  token?: string,
) {
  const headers: Record<string, string> = {};
  if (body !== undefined) headers["content-type"] = "application/json";
  if (token) headers.authorization = `Bearer ${token}`;
  return SELF.fetch(`${base}${path}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
}

async function register(username: string) {
  const response = await call("POST", "/api/register", {
    username,
    salt: SALT,
    verifier: VERIFIER,
    device: "laptop",
    progress: [],
  });
  expect(response.status).toBe(201);
  return (await response.json()) as { username: string; token: string };
}

async function count(sql: string, username: string): Promise<number> {
  const row = await env.DB.prepare(sql)
    .bind(username)
    .first<{ count: number }>();
  return row?.count ?? 0;
}

describe("session lifecycle", () => {
  it("issues sessions with a 30-day expiry", async () => {
    await register("sessionuser");
    const row = await env.DB.prepare(
      `SELECT created_at, expires_at FROM sessions WHERE username = ?`,
    )
      .bind("sessionuser")
      .first<{ created_at: number; expires_at: number }>();

    expect(row).not.toBeNull();
    expect(row!.expires_at - row!.created_at).toBe(2_592_000);
  });

  it("revokes the presented session on logout and stays idempotent", async () => {
    const account = await register("logoutuser");

    const logout = await call("POST", "/api/logout", {}, account.token);
    expect(logout.status).toBe(200);
    await expect(logout.json()).resolves.toEqual({ ok: true });

    const revoked = await call("POST", "/api/sync", { progress: [] }, account.token);
    expect(revoked.status).toBe(401);
    await expect(revoked.json()).resolves.toHaveProperty("error");

    const again = await call("POST", "/api/logout", {}, account.token);
    expect(again.status).toBe(200);
    await expect(again.json()).resolves.toEqual({ ok: true });

    const anonymous = await call("POST", "/api/logout", {});
    expect(anonymous.status).toBe(200);
    await expect(anonymous.json()).resolves.toEqual({ ok: true });
  });

  it("rejects an expired session with 401 JSON", async () => {
    const account = await register("expireduser");
    await env.DB.prepare(
      `UPDATE sessions SET expires_at = 0 WHERE username = ?`,
    )
      .bind("expireduser")
      .run();

    const response = await call(
      "POST",
      "/api/sync",
      { progress: [] },
      account.token,
    );
    expect(response.status).toBe(401);
    expect(response.headers.get("content-type")).toContain("application/json");
    const body = (await response.json()) as { error?: unknown };
    expect(typeof body.error).toBe("string");
  });

  it("deletes the account and cascades sessions and progress", async () => {
    const account = await register("deleteuser");
    const merged = await call(
      "POST",
      "/api/sync",
      {
        device: "laptop",
        progress: [
          {
            novel_id: "fixture-delete",
            chapter: 2,
            offset: 0.5,
            updated_at: 1_000,
          },
        ],
        library: [
          {
            key: "fixture@delete",
            plugin_id: "fixture",
            path: "/delete",
            title: "Delete me",
            chapter_count: 1,
            added_at: 1_000,
            updated_at: 1_000,
            in_library: true,
            library_updated_at: 1_000,
          },
        ],
      },
      account.token,
    );
    expect(merged.status).toBe(200);
    expect(
      await count(
        `SELECT COUNT(*) AS count FROM sessions WHERE username = ?`,
        "deleteuser",
      ),
    ).toBeGreaterThan(0);
    expect(
      await count(
        `SELECT COUNT(*) AS count FROM progress WHERE username = ?`,
        "deleteuser",
      ),
    ).toBe(1);
    expect(
      await count(
        `SELECT COUNT(*) AS count FROM library WHERE username = ?`,
        "deleteuser",
      ),
    ).toBe(1);

    const deleted = await call("DELETE", "/api/account", undefined, account.token);
    expect(deleted.status).toBe(200);
    await expect(deleted.json()).resolves.toEqual({ ok: true });

    expect(
      await count(
        `SELECT COUNT(*) AS count FROM users WHERE username = ?`,
        "deleteuser",
      ),
    ).toBe(0);
    expect(
      await count(
        `SELECT COUNT(*) AS count FROM sessions WHERE username = ?`,
        "deleteuser",
      ),
    ).toBe(0);
    expect(
      await count(
        `SELECT COUNT(*) AS count FROM progress WHERE username = ?`,
        "deleteuser",
      ),
    ).toBe(0);
    expect(
      await count(
        `SELECT COUNT(*) AS count FROM library WHERE username = ?`,
        "deleteuser",
      ),
    ).toBe(0);

    const revoked = await call(
      "POST",
      "/api/sync",
      { progress: [] },
      account.token,
    );
    expect(revoked.status).toBe(401);
    await expect(revoked.json()).resolves.toHaveProperty("error");

    const secondDelete = await call(
      "DELETE",
      "/api/account",
      undefined,
      account.token,
    );
    expect(secondDelete.status).toBe(401);
    await expect(secondDelete.json()).resolves.toHaveProperty("error");

    const missing = await call("DELETE", "/api/account");
    expect(missing.status).toBe(401);
    await expect(missing.json()).resolves.toHaveProperty("error");
  });

  it("prunes expired sessions when a new one is issued", async () => {
    const account = await register("pruneuser");
    await env.DB.batch([
      env.DB.prepare(
        `INSERT INTO sessions (token_hash, username, created_at, expires_at)
         VALUES (?, ?, ?, ?)`,
      ).bind("expired-session-for-pruneuser", "pruneuser", 1, 0),
      env.DB.prepare(
        `INSERT INTO sessions (token_hash, username, created_at, expires_at)
         VALUES (?, ?, ?, ?)`,
      ).bind("expired-session-other", "pruneuser", 1, 0),
    ]);

    const login = await call("POST", "/api/login", {
      username: "pruneuser",
      verifier: VERIFIER,
      device: "laptop",
      progress: [],
    });
    expect(login.status).toBe(200);
    const next = (await login.json()) as { token: string };

    expect(
      await env.DB.prepare(
        `SELECT COUNT(*) AS count FROM sessions WHERE token_hash LIKE 'expired-session-%'`,
      ).first<{ count: number }>(),
    ).toEqual({ count: 0 });

    expect(
      (
        await call(
          "POST",
          "/api/sync",
          { progress: [] },
          account.token,
        )
      ).status,
    ).toBe(200);
    expect(
      (
        await call("POST", "/api/sync", { progress: [] }, next.token)
      ).status,
    ).toBe(200);
  });
});

describe("body limits and CORS", () => {
  it("returns JSON 413 for oversized auth and sync bodies", async () => {
    const huge = "x".repeat(300 * 1024);
    const payloads: Array<[string, unknown]> = [
      ["/api/salt", { username: huge }],
      [
        "/api/register",
        { username: "biguser", salt: SALT, verifier: VERIFIER, device: huge },
      ],
      [
        "/api/login",
        { username: "biguser", verifier: VERIFIER, device: huge },
      ],
      ["/api/sync", { device: huge, progress: [] }],
    ];

    for (const [path, body] of payloads) {
      const response = await call("POST", path, body);
      expect(response.status, path).toBe(413);
      expect(response.headers.get("content-type"), path).toContain(
        "application/json",
      );
      await expect(response.json(), path).resolves.toEqual({
        error: BODY_LIMIT_MESSAGE,
      });
    }
  });

  it("does not apply the auth body limit to the fetch proxy", async () => {
    const huge = "x".repeat(300 * 1024);
    const response = await call("POST", "/api/fetch", {
      source: "novelhi",
      url: "https://example.com",
      padding: huge,
    });
    expect(response.status).toBe(401);
  });

  it("advertises DELETE for CORS preflight", async () => {
    const response = await SELF.fetch(`${base}/api/account`, {
      method: "OPTIONS",
      headers: {
        origin: "https://taishan.barei.cc",
        "access-control-request-method": "DELETE",
      },
    });
    expect(response.status).toBe(204);
    expect(response.headers.get("access-control-allow-origin")).toBe(
      "https://taishan.barei.cc",
    );
    expect(response.headers.get("access-control-allow-methods")).toContain(
      "DELETE",
    );
  });
});
