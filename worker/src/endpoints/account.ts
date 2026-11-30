import { contentJson, OpenAPIRoute } from "chanfana";
import { bearerHeadersSchema, errorSchema, okSchema } from "../schemas";
import { authenticate } from "../auth";
import type { AppContext } from "../types";

export class Account extends OpenAPIRoute {
  public schema = {
    tags: ["auth"],
    summary: "Delete the account and all synced data",
    request: { headers: bearerHeadersSchema },
    responses: {
      "200": {
        description: "The account was deleted",
        ...contentJson(okSchema),
      },
      "401": {
        description: "Missing or expired session",
        ...contentJson(errorSchema),
      },
    },
  };

  public async handle(c: AppContext) {
    const session = await authenticate(c.req.raw, c.env);
    if (session instanceof Response) return session;

    await c.env.DB.prepare(`DELETE FROM users WHERE username = ?`)
      .bind(session.username)
      .run();
    return c.json({ ok: true });
  }
}
