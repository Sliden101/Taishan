import { ApiException, fromHono } from "chanfana";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import type { ContentfulStatusCode } from "hono/utils/http-status";
import { Account } from "./endpoints/account";
import { Health } from "./endpoints/health";
import { coverProxy } from "./endpoints/cover";
import { fetchProxy } from "./endpoints/fetch";
import { Login } from "./endpoints/login";
import { Logout } from "./endpoints/logout";
import { Register } from "./endpoints/register";
import { Salt } from "./endpoints/salt";
import { Sync } from "./endpoints/sync";
import type { Bindings } from "./types";

const BODY_LIMIT_BYTES = 256 * 1024;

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
    c.header("Access-Control-Allow-Methods", "GET,POST,DELETE,OPTIONS");
    c.header("Access-Control-Allow-Headers", "Authorization,Content-Type");
    c.header("Access-Control-Max-Age", "86400");
  }
  if (c.req.method === "OPTIONS") return c.body(null, 204);
  await next();
});

const bodyLimitError = { error: "Request body must be 256 KiB or smaller" };

const limitAuthBody = bodyLimit({
  maxSize: BODY_LIMIT_BYTES,
  onError: (c) => c.json(bodyLimitError, 413),
});

/**
 * Hono's bodyLimit relies on Content-Length or a stream error that chanfana
 * would swallow while parsing JSON. Buffer unmeasured bodies ourselves so an
 * oversized chunked request still gets a 413 before validation.
 */
for (const path of ["/api/salt", "/api/register", "/api/login", "/api/sync"]) {
  app.use(path, async (c, next) => {
    const raw = c.req.raw;
    const hasLength =
      raw.headers.has("content-length") &&
      !raw.headers.has("transfer-encoding");
    if (!raw.body || hasLength) return next();

    const reader = raw.body.getReader();
    const chunks: Uint8Array[] = [];
    let size = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > BODY_LIMIT_BYTES) {
        await reader.cancel();
        return c.json(bodyLimitError, 413);
      }
      chunks.push(value);
    }

    const body = new Uint8Array(size);
    let offset = 0;
    for (const chunk of chunks) {
      body.set(chunk, offset);
      offset += chunk.byteLength;
    }
    const headers = new Headers(raw.headers);
    headers.delete("transfer-encoding");
    headers.set("content-length", String(size));
    c.req.raw = new Request(raw, { body, headers });
    await next();
  });
  app.use(path, limitAuthBody);
}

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
openapi.post("/api/logout", Logout);
openapi.delete("/api/account", Account);
app.post("/api/fetch", fetchProxy);
app.get("/api/cover", coverProxy);

export default app;
