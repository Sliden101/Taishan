import { ApiException, fromHono } from "chanfana";
import { Hono } from "hono";
import type { ContentfulStatusCode } from "hono/utils/http-status";
import { Health } from "./endpoints/health";
import { coverProxy } from "./endpoints/cover";
import { fetchProxy } from "./endpoints/fetch";
import { Login } from "./endpoints/login";
import { Register } from "./endpoints/register";
import { Salt } from "./endpoints/salt";
import { Sync } from "./endpoints/sync";
import type { Bindings } from "./types";

const app = new Hono<{ Bindings: Bindings }>();

app.use("*", async (c, next) => {
  const origin = c.req.header("origin") ?? "";
  const allowed = (c.env.WEB_ORIGINS ?? "")
    .split(",")
    .map((value) => value.trim())
    .filter(Boolean);
  if (origin && allowed.includes(origin)) {
    c.header("Access-Control-Allow-Origin", origin);
    c.header("Vary", "Origin");
    c.header("Access-Control-Allow-Methods", "GET,POST,OPTIONS");
    c.header("Access-Control-Allow-Headers", "Authorization,Content-Type");
    c.header("Access-Control-Max-Age", "86400");
  }
  if (c.req.method === "OPTIONS") return c.body(null, 204);
  await next();
});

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
app.post("/api/fetch", fetchProxy);
app.get("/api/cover", coverProxy);

export default app;
