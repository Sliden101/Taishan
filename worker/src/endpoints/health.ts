import { contentJson, OpenAPIRoute } from "chanfana";
import { z } from "zod";
import type { AppContext } from "../types";

export class Health extends OpenAPIRoute {
  public schema = {
    tags: ["system"],
    summary: "Health check",
    responses: {
      "200": {
        description: "The sync service is running",
        ...contentJson(z.object({ ok: z.boolean(), service: z.string() })),
      },
    },
  };

  public async handle(c: AppContext) {
    return c.json({ ok: true, service: "taishan-sync" });
  }
}
