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

async function register(username: string, password = "correct horse") {
  const response = await post("/api/register", {
    username,
    password,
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

  it("registers, syncs, and restores a session", async () => {
    const account = await register("alice");
    expect(account.username).toBe("alice");
    expect(account.token).toHaveLength(64);

    const synced = await post(
      "/api/sync",
      {
        device: "phone",
        progress: [
          {
            novel_id: "lantern",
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
    expect(reply.username).toBe("alice");
    expect(reply.progress).toEqual([
      {
        novel_id: "lantern",
        chapter: 3,
        offset: 0.25,
        updated_at: 3_000,
        device: "phone",
      },
    ]);
  });

  it("rejects duplicate usernames and bad passwords", async () => {
    await register("bob");
    const duplicate = await post("/api/register", {
      username: "bob",
      password: "correct horse",
      device: "laptop",
      progress: [],
    });
    expect(duplicate.status).toBe(409);

    const bad = await post("/api/login", {
      username: "bob",
      password: "wrong password",
      device: "laptop",
      progress: [],
    });
    expect(bad.status).toBe(401);
  });

  it("merges last-write-wins on login", async () => {
    const account = await register("carol");
    await post(
      "/api/sync",
      {
        device: "laptop",
        progress: [
          {
            novel_id: "lantern",
            chapter: 3,
            offset: 0.1,
            updated_at: 3_000,
          },
        ],
      },
      account.token,
    );

    const login = await post("/api/login", {
      username: "carol",
      password: "correct horse",
      device: "phone",
      progress: [
        {
          novel_id: "lantern",
          chapter: 1,
          offset: 0,
          updated_at: 500,
        },
        {
          novel_id: "signal",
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
    const lantern = reply.progress.find((row) => row.novel_id === "lantern");
    const signal = reply.progress.find((row) => row.novel_id === "signal");
    expect(lantern).toMatchObject({ chapter: 3, device: "laptop" });
    expect(signal).toMatchObject({ chapter: 1, device: "phone" });
  });

  it("clamps offsets and drops invalid rows", async () => {
    const account = await register("dave");
    const response = await post(
      "/api/sync",
      {
        device: "laptop",
        progress: [
          {
            novel_id: "lantern",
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
    expect(reply.progress[0]).toMatchObject({ novel_id: "lantern", offset: 1 });
  });
});
