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

const SALT = "b".repeat(32);
const VERIFIER = "a".repeat(64);
const OTHER_VERIFIER = "c".repeat(64);

async function register(username: string) {
  const response = await post("/api/register", {
    username,
    salt: SALT,
    verifier: VERIFIER,
    device: "laptop",
    progress: [],
  });
  expect(response.status).toBe(201);
  return (await response.json()) as {
    username: string;
    token: string;
    progress: Array<Record<string, unknown>>;
  };
}

describe("taishan-sync worker", () => {
  it("answers health checks", async () => {
    const response = await SELF.fetch(`${base}/api/health`);
    expect(response.status).toBe(200);
    await expect(response.json()).resolves.toEqual({
      ok: true,
      service: "taishan-sync",
    });
  });

  it("returns a stable salt for an account", async () => {
    const unknown = await post("/api/salt", { username: "nobody" });
    expect(unknown.status).toBe(200);
    const unknownSalt = (await unknown.json()) as { salt: string; kdf: string };
    expect(unknownSalt.salt).toMatch(/^[0-9a-f]{32}$/);
    expect(unknownSalt.kdf).toBe("argon2id-v1");

    await register("alice");
    const known = await post("/api/salt", { username: "alice" });
    await expect(known.json()).resolves.toEqual({
      salt: SALT,
      kdf: "argon2id-v1",
    });
  });

  it("registers, syncs, and restores a session", async () => {
    const account = await register("bob");
    expect(account.username).toBe("bob");
    expect(account.token).toHaveLength(64);

    const synced = await post(
      "/api/sync",
      {
        device: "phone",
        progress: [
          {
            novel_id: "fixture-a",
            chapter: 3,
            offset: 0.25,
            updated_at: 3_000,
          },
        ],
      },
      account.token,
    );
    expect(synced.status).toBe(200);
    const reply = (await synced.json()) as {
      username: string;
      progress: Array<Record<string, unknown>>;
    };
    expect(reply.username).toBe("bob");
    expect(reply.progress).toEqual([
      {
        novel_id: "fixture-a",
        chapter: 3,
        offset: 0.25,
        updated_at: 3_000,
        device: "phone",
      },
    ]);
  });

  it("rejects duplicate usernames and bad passwords", async () => {
    await register("erin");
    const duplicate = await post("/api/register", {
      username: "erin",
      salt: SALT,
      verifier: VERIFIER,
      device: "laptop",
      progress: [],
    });
    expect(duplicate.status).toBe(409);

    const bad = await post("/api/login", {
      username: "erin",
      verifier: OTHER_VERIFIER,
      device: "laptop",
      progress: [],
    });
    expect(bad.status).toBe(401);
  });

  it("merges last-write-wins on login", async () => {
    const account = await register("frank");
    await post(
      "/api/sync",
      {
        device: "laptop",
        progress: [
          {
            novel_id: "fixture-a",
            chapter: 3,
            offset: 0.1,
            updated_at: 3_000,
          },
        ],
      },
      account.token,
    );

    const login = await post("/api/login", {
      username: "frank",
      verifier: VERIFIER,
      device: "phone",
      progress: [
        {
          novel_id: "fixture-a",
          chapter: 1,
          offset: 0,
          updated_at: 500,
        },
        {
          novel_id: "fixture-b",
          chapter: 1,
          offset: 0.25,
          updated_at: 4_000,
        },
      ],
    });
    expect(login.status).toBe(200);
    const reply = (await login.json()) as {
      progress: Array<Record<string, unknown>>;
    };
    const fixtureA = reply.progress.find((row) => row.novel_id === "fixture-a");
    const fixtureB = reply.progress.find((row) => row.novel_id === "fixture-b");
    expect(fixtureA).toMatchObject({ chapter: 3, device: "laptop" });
    expect(fixtureB).toMatchObject({ chapter: 1, device: "phone" });
  });

  it("clamps offsets and drops invalid rows", async () => {
    const account = await register("grace");
    const response = await post(
      "/api/sync",
      {
        device: "laptop",
        progress: [
          {
            novel_id: "fixture-a",
            chapter: 0,
            offset: 2,
            updated_at: 5_000,
          },
          {
            novel_id: "",
            chapter: 0,
            offset: 0,
            updated_at: 5_000,
          },
        ],
      },
      account.token,
    );
    expect(response.status).toBe(200);
    const reply = (await response.json()) as {
      progress: Array<Record<string, unknown>>;
    };
    expect(reply.progress).toHaveLength(1);
    expect(reply.progress[0]).toMatchObject({ novel_id: "fixture-a", offset: 1 });
  });
});
