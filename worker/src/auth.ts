import type { Bindings } from "./types";

const encoder = new TextEncoder();
export const KDF_ID = "argon2id-v1";
export const SESSION_TTL_SECONDS = 2_592_000;

export function bytesToHex(bytes: Uint8Array): string {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export function randomHex(bytes: number): string {
  return bytesToHex(crypto.getRandomValues(new Uint8Array(bytes)));
}

export function truncateChars(value: string, max: number): string {
  return Array.from(value).slice(0, max).join("");
}

export function normalizeUsername(value: string): string {
  return value.trim().toLowerCase();
}

export function validUsername(username: string): boolean {
  return /^[a-z0-9_-]{3,32}$/.test(username);
}

export function validHex(value: string, bytes: number): boolean {
  return value.length === bytes * 2 && /^[0-9a-f]+$/i.test(value);
}

export async function hashVerifier(verifier: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", encoder.encode(verifier));
  return bytesToHex(new Uint8Array(digest));
}

export async function hashToken(token: string): Promise<string> {
  const digest = await crypto.subtle.digest(
    "SHA-256",
    encoder.encode(`taishan-sync-token:${token}`),
  );
  return bytesToHex(new Uint8Array(digest));
}

export interface AuthSession {
  username: string;
  token: string;
  tokenHash: string;
}

/**
 * SQLite has no strict typing, so accept legacy millisecond timestamps in
 * expires_at while new rows use Unix seconds.
 */
function expirySeconds(expiresAt: number): number {
  return expiresAt > 100_000_000_000
    ? Math.floor(expiresAt / 1000)
    : expiresAt;
}

function unauthorized(message: string): Response {
  return new Response(JSON.stringify({ error: message }), {
    status: 401,
    headers: { "content-type": "application/json; charset=utf-8" },
  });
}

function bearerToken(request: Request): string {
  const header = request.headers.get("authorization") ?? "";
  return header.startsWith("Bearer ") ? header.slice(7) : "";
}

/**
 * Insert a new 30-day session for username and prune expired sessions. Extra
 * statements are run in the same batch so registration can create the user and
 * its first session atomically.
 */
export async function issueSession(
  db: D1Database,
  username: string,
  before: D1PreparedStatement[] = [],
): Promise<string> {
  const token = randomHex(32);
  const tokenHash = await hashToken(token);
  const createdAt = Math.floor(Date.now() / 1000);
  await db.batch([
    ...before,
    db
      .prepare(
        `DELETE FROM sessions
         WHERE CASE WHEN expires_at > 100000000000
                    THEN expires_at / 1000
                    ELSE expires_at END <= ?`,
      )
      .bind(createdAt),
    db
      .prepare(
        `INSERT INTO sessions (token_hash, username, created_at, expires_at)
         VALUES (?, ?, ?, ?)`,
      )
      .bind(tokenHash, username, createdAt, createdAt + SESSION_TTL_SECONDS),
  ]);
  return token;
}

/**
 * Resolve the bearer token to a live session. Missing, unknown, and expired
 * sessions all produce a 401 JSON response.
 */
export async function authenticate(
  request: Request,
  env: Bindings,
): Promise<AuthSession | Response> {
  const token = bearerToken(request);
  if (!token) return unauthorized("Sign in to sync");

  const tokenHash = await hashToken(token);
  const session = await env.DB.prepare(
    `SELECT username, expires_at FROM sessions WHERE token_hash = ?`,
  )
    .bind(tokenHash)
    .first<{ username: string; expires_at: number }>();

  if (!session || expirySeconds(session.expires_at) <= Math.floor(Date.now() / 1000)) {
    return unauthorized("This session has expired; sign in again");
  }

  return { username: session.username, token, tokenHash };
}

export function timingSafeEqualHex(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) {
    diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  }
  return diff === 0;
}
