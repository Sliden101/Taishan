import type { ContentfulStatusCode } from "hono/utils/http-status";
import type { AppContext } from "./types";

export function fail(c: AppContext, status: ContentfulStatusCode, message: string) {
  return c.json({ error: message }, status);
}
