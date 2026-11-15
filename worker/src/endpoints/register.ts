import { contentJson, OpenAPIRoute } from "chanfana";
import { authSchema, errorSchema, replySchema } from "../schemas";
import {
  hashVerifier,
  hashToken,
  KDF_ID,
  normalizeUsername,
  randomHex,
  validHex,
  validUsername,
} from "../auth";
import { libraryFor, mergeLibraryRows, mergeRows, rowsFor } from "../db";
import { fail } from "../responses";
import type { AppContext } from "../types";

export class Register extends OpenAPIRoute {
  public schema = {
    tags: ["auth"],
    summary: "Create an account",
    request: { body: contentJson(authSchema) },
    responses: {
      "201": {
        description: "Account created",
        ...contentJson(replySchema),
      },
      "400": { description: "Invalid account data", ...contentJson(errorSchema) },
      "409": { description: "Username already taken", ...contentJson(errorSchema) },
    },
  };

  public async handle(c: AppContext) {
    const data = await this.getValidatedData<typeof this.schema>();
    const body = data.body;
    const username = normalizeUsername(body.username);

    if (!validUsername(username)) {
      return fail(c, 400, "Username must be 3–32 letters, digits, _ or -");
    }
    if (!body.salt || !validHex(body.salt, 16) || !validHex(body.verifier, 32)) {
      return fail(c, 400, "Invalid password proof");
    }

    const token = randomHex(32);
    const tokenHash = await hashToken(token);
    const now = Date.now();

    try {
      await c.env.DB.batch([
        c.env.DB.prepare(
          `INSERT INTO users
             (username, salt, kdf, verifier_hash, created_at)
           VALUES (?, ?, ?, ?, ?)`,
        ).bind(
          username,
          body.salt,
          KDF_ID,
          await hashVerifier(body.verifier),
          now,
        ),
        c.env.DB.prepare(
          `INSERT INTO sessions (token_hash, username, created_at)
           VALUES (?, ?, ?)`,
        ).bind(tokenHash, username, now),
      ]);
    } catch (error) {
      if (String(error).includes("UNIQUE")) {
        return fail(c, 409, "That username is taken");
      }
      throw error;
    }

    await mergeRows(c.env.DB, username, body.device ?? "", body.progress ?? []);
    await mergeLibraryRows(c.env.DB, username, body.library ?? []);
    return c.json(
      {
        username,
        token,
        progress: await rowsFor(c.env.DB, username),
        library: await libraryFor(c.env.DB, username),
        synced_at: Date.now(),
      },
      201,
    );
  }
}
