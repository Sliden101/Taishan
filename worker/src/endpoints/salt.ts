import { contentJson, OpenAPIRoute } from "chanfana";
import { KDF_ID, normalizeUsername, randomHex } from "../auth";
import { saltReplySchema, saltSchema } from "../schemas";
import type { AppContext } from "../types";

interface SaltRow {
  salt: string;
  kdf: string;
}

export class Salt extends OpenAPIRoute {
  public schema = {
    tags: ["auth"],
    summary: "Fetch the salt for an account",
    request: { body: contentJson(saltSchema) },
    responses: {
      "200": {
        description: "Password salt, or a random salt for an unknown account",
        ...contentJson(saltReplySchema),
      },
    },
  };

  public async handle(c: AppContext) {
    const data = await this.getValidatedData<typeof this.schema>();
    const username = normalizeUsername(data.body.username);
    const user = await c.env.DB.prepare(
      `SELECT salt, kdf FROM users WHERE username = ?`,
    )
      .bind(username)
      .first<SaltRow>();
    return c.json({
      salt: user?.salt ?? randomHex(16),
      kdf: user?.kdf ?? KDF_ID,
    });
  }
}
