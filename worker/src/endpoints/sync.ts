import { contentJson, OpenAPIRoute } from "chanfana";
import { bearerHeadersSchema, errorSchema, replySchema, syncSchema } from "../schemas";
import { authenticate } from "../auth";
import { libraryFor, mergeLibraryRows, mergeRows, rowsFor } from "../db";
import type { AppContext } from "../types";

export class Sync extends OpenAPIRoute {
  public schema = {
    tags: ["sync"],
    summary: "Merge and fetch progress",
    request: {
      headers: bearerHeadersSchema,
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
    const session = await authenticate(c.req.raw, c.env);
    if (session instanceof Response) return session;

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
