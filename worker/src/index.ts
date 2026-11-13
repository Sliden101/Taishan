import { ApiException, fromHono } from "chanfana";
import { Hono } from "hono";
import type { ContentfulStatusCode } from "hono/utils/http-status";
import { Health } from "./endpoints/health";
import { Login } from "./endpoints/login";
import { Register } from "./endpoints/register";
import { Salt } from "./endpoints/salt";
import { Sync } from "./endpoints/sync";
import type { Bindings } from "./types";

const app = new Hono<{ Bindings: Bindings }>();

app.onError((err, c) => {
  if (err instanceof ApiException) {
    const errors = err.buildResponse();
    const message = Array.isArray(errors)
      ? errors
          .map((entry: { message?: string }) => entry.message)
          .filter(Boolean)
          .join("; ")
      : String(errors);
    return c.json(
      { error: message || "Invalid request" },
      err.status as ContentfulStatusCode,
    );
  }

  console.error("taishan-sync:", err);
  return c.json({ error: "Internal Server Error" }, 500);
});

const openapi = fromHono(app, {
  docs_url: "/",
  schema: {
    info: {
      title: "Taishan Sync API",
      version: "0.1.0",
      description:
        "Account, session, and last-write-wins progress sync for Taishan.",
    },
  },
});

openapi.get("/api/health", Health);
openapi.post("/api/salt", Salt);
openapi.post("/api/register", Register);
openapi.post("/api/login", Login);
openapi.post("/api/sync", Sync);

export default app;
