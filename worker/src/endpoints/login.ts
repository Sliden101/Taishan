import { contentJson, OpenAPIRoute } from "chanfana";
import { authSchema, errorSchema, replySchema } from "../schemas";
import {
  hashPassword,
  hashToken,
  normalizeUsername,
  randomHex,
  timingSafeEqualHex,
} from "../auth";
import { mergeRows, rowsFor } from "../db";
import { fail } from "../responses";
import type { AppContext } from "../types";

interface UserRow {
  username: string;
  password_salt: string;
  password_hash: string;
  password_iterations: number;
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
      `SELECT username, password_salt, password_hash, password_iterations
       FROM users WHERE username = ?`,
    )
      .bind(username)
      .first<UserRow>();

    if (!user) return fail(c, 401, "Incorrect username or password");

    const candidate = await hashPassword(
      body.password,
      user.password_salt,
      user.password_iterations,
    );
    if (!timingSafeEqualHex(candidate, user.password_hash)) {
      return fail(c, 401, "Incorrect username or password");
    }

    const token = randomHex(32);
    const tokenHash = await hashToken(token);
    const now = Date.now();
    await c.env.DB.batch([
      c.env.DB.prepare(
        `INSERT INTO sessions (token_hash, username, created_at)
         VALUES (?, ?, ?)`,
      ).bind(tokenHash, username, now),
    ]);
    await mergeRows(c.env.DB, username, body.device ?? "", body.progress ?? []);

    return c.json({
      username,
      token,
      progress: await rowsFor(c.env.DB, username),
      synced_at: Date.now(),
    });
  }
}
