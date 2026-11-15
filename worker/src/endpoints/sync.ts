import { contentJson, OpenAPIRoute } from "chanfana";
import { z } from "zod";
import { errorSchema, replySchema, syncSchema } from "../schemas";
import { hashToken } from "../auth";
import { libraryFor, mergeLibraryRows, mergeRows, rowsFor } from "../db";
import { fail } from "../responses";
import type { AppContext } from "../types";

interface SessionRow {
  username: string;
}

export class Sync extends OpenAPIRoute {
  public schema = {
    tags: ["sync"],
    summary: "Merge and fetch progress",
    request: {
      headers: syncHeaders(),
      body: contentJson(syncSchema),
    },
    responses: {
      "200": { description: "Merged progress", ...contentJson(replySchema) },
      "401": {
        description: "Missing or expired session",
        ...contentJson(errorSchema),
      },
    },
  };

  public async handle(c: AppContext) {
    const header = c.req.header("authorization") ?? "";
    const token = header.startsWith("Bearer ") ? header.slice(7) : "";
    if (!token) return fail(c, 401, "Sign in to sync");

    const session = await c.env.DB.prepare(
      `SELECT username FROM sessions WHERE token_hash = ?`,
    )
      .bind(await hashToken(token))
      .first<SessionRow>();
    if (!session) {
      return fail(c, 401, "This session has expired; sign in again");
    }

    const data = await this.getValidatedData<typeof this.schema>();
    const body = data.body;
    await mergeRows(
      c.env.DB,
      session.username,
      body.device ?? "",
      body.progress ?? [],
    );
    await mergeLibraryRows(c.env.DB, session.username, body.library ?? []);

    return c.json({
      username: session.username,
      progress: await rowsFor(c.env.DB, session.username),
      library: await libraryFor(c.env.DB, session.username),
      synced_at: Date.now(),
    });
  }
}

function syncHeaders() {
  return z.object({
    authorization: z.string().optional(),
  });
}
