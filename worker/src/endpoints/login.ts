import { contentJson, OpenAPIRoute } from "chanfana";
import { authSchema, errorSchema, replySchema } from "../schemas";
import {
  hashVerifier,
  hashToken,
  KDF_ID,
  normalizeUsername,
  randomHex,
  timingSafeEqualHex,
  validHex,
} from "../auth";
import { libraryFor, mergeLibraryRows, mergeRows, rowsFor } from "../db";
import { fail } from "../responses";
import type { AppContext } from "../types";

interface UserRow {
  username: string;
  kdf: string;
  verifier_hash: string;
}

export class Login extends OpenAPIRoute {
  public schema = {
    tags: ["auth"],
    summary: "Sign in and merge local progress",
    request: { body: contentJson(authSchema) },
    responses: {
      "200": { description: "Signed in", ...contentJson(replySchema) },
      "401": {
        description: "Incorrect username or password",
        ...contentJson(errorSchema),
      },
    },
  };

  public async handle(c: AppContext) {
    const data = await this.getValidatedData<typeof this.schema>();
    const body = data.body;
    const username = normalizeUsername(body.username);
    const user = await c.env.DB.prepare(
      `SELECT username, kdf, verifier_hash
       FROM users WHERE username = ?`,
    )
      .bind(username)
      .first<UserRow>();

    if (
      !user ||
      user.kdf !== KDF_ID ||
      !validHex(body.verifier, 32) ||
      !timingSafeEqualHex(
        await hashVerifier(body.verifier),
        user.verifier_hash,
      )
    ) {
      return fail(c, 401, "Incorrect username or password");
    }

    const token = randomHex(32);
    const tokenHash = await hashToken(token);
    const now = Date.now();
    await c.env.DB.prepare(
      `INSERT INTO sessions (token_hash, username, created_at)
       VALUES (?, ?, ?)`,
    )
      .bind(tokenHash, username, now)
      .run();
    await mergeRows(c.env.DB, username, body.device ?? "", body.progress ?? []);
    await mergeLibraryRows(c.env.DB, username, body.library ?? []);

    return c.json({
      username,
      token,
      progress: await rowsFor(c.env.DB, username),
      library: await libraryFor(c.env.DB, username),
      synced_at: Date.now(),
    });
  }
}
