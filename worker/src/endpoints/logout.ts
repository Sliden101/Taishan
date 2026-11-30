import { contentJson, OpenAPIRoute } from "chanfana";
import { bearerHeadersSchema, okSchema } from "../schemas";
import { hashToken } from "../auth";
import type { AppContext } from "../types";

export class Logout extends OpenAPIRoute {
  public schema = {
    tags: ["auth"],
    summary: "Revoke the current session",
    request: { headers: bearerHeadersSchema },
    responses: {
      "200": {
        description: "The session is gone (idempotent)",
        ...contentJson(okSchema),
      },
    },
  };

  public async handle(c: AppContext) {
    const header = c.req.header("authorization") ?? "";
    const token = header.startsWith("Bearer ") ? header.slice(7) : "";
    if (token) {
      await c.env.DB.prepare(`DELETE FROM sessions WHERE token_hash = ?`)
        .bind(await hashToken(token))
        .run();
    }
    return c.json({ ok: true });
  }
}
