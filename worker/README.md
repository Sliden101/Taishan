# Taishan Sync on Cloudflare Workers

A protocol-compatible implementation of `taishan-sync` for a free Cloudflare Workers + D1
deployment. It stores reading progress and the shelf: membership plus lightweight story metadata.
The Rust client can point at either the local server or this Worker; both speak the same
`/api/salt`, `/api/register`, `/api/login`, `/api/sync`, `/api/logout`, and `/api/account` JSON
protocol.

## Free-plan fit

- **Workers Free:** 100,000 requests/day and 10 ms CPU per request.
- **D1 Free:** 5 GB storage and daily read/write allowances.
- Password hardening is client-side: Taishan fetches a per-account salt and derives an Argon2id
  verifier (64 MiB, 3 passes) on the device. The Worker only hashes that verifier with SHA-256, so
  it does no memory-hard KDF and fits the free CPU budget.
- Bearer tokens are random 256-bit values. Only their SHA-256 hashes are stored.
- Sessions expire 30 days after creation. Expired rows are pruned whenever a new session is issued.
- Auth and sync JSON request bodies are capped at 256 KiB.
- The verifier is password-equivalent on the wire. Always use HTTPS in production.

## Sessions, logout, and account deletion

Sessions have `expires_at = created_at + 2,592,000` Unix seconds (30 days). Account and sync
endpoints return `401` with a JSON `{"error": "..."}` body for a missing, unknown, revoked, or
expired bearer token.

- `POST /api/logout` with `Authorization: Bearer <token>` deletes the presented session. It is
  idempotent: missing, unknown, or already-revoked tokens still return `200 {"ok": true}`.
- `DELETE /api/account` with a valid bearer token deletes the user row. Foreign-key cascades remove
  that user's sessions, progress, and shelf rows, and the token stops working immediately. It
  returns `200 {"ok": true}`; a missing or expired token returns `401 {"error": "..."}`.
- `POST /api/salt`, `/api/register`, `/api/login`, and `/api/sync` reject bodies over 256 KiB with
  `413 {"error": "Request body must be 256 KiB or smaller"}`. The proxy endpoints `/api/fetch` and
  `/api/cover` keep their own response limits and are not subject to this request-body cap.

## Edge rate limiting

The Worker does not count requests itself. Configure these two Cloudflare rate-limiting rules at
the edge (dashboard → Security → WAF → Rate limiting rules) so abuse never reaches D1:

| Rule | Matching expression | Rate | Action |
| --- | --- | --- | --- |
| Auth per IP | `(http.request.method eq "POST" and http.request.uri.path in {"/api/salt" "/api/register" "/api/login" "/api/logout"}) or (http.request.method eq "DELETE" and http.request.uri.path eq "/api/account")` | 10 requests per 60 seconds, counted by `ip.src` | Block for 60 seconds |
| Sync per IP | `http.request.method eq "POST" and http.request.uri.path eq "/api/sync"` | 60 requests per 60 seconds, counted by `ip.src` | Block for 60 seconds |

The auth rule covers salt lookup, registration, login, logout, and account deletion; the sync rule
covers progress and shelf merges. Tune the limits to client behaviour, but keep them edge-side.

## Local development

```sh
cd worker
pnpm install
pnpm db:migrate:local
pnpm dev
```

The Worker listens on `http://127.0.0.1:8788` by default. Check it:

```sh
curl http://127.0.0.1:8788/api/health
```

Point Taishan at it:

```sh
TAISHAN_SYNC_URL=http://127.0.0.1:8788 cargo run -p taishan
```

Or enter `http://127.0.0.1:8788` on the sign-in form.

The OpenAPI document and interactive docs are served at `/`.

On NixOS, Wrangler's bundled `workerd` is a generic dynamically linked binary. Local `pnpm dev` and
`pnpm test` need `nix-ld` enabled, or the `workerd` binary patched with the Nix glibc interpreter.
Deployment (`pnpm deploy`) does not launch `workerd`.

## Deploy

1. Install dependencies:

   ```sh
   cd worker
   pnpm install
   ```

2. Log in to Cloudflare:

   ```sh
   pnpm exec wrangler login
   ```

3. Create the D1 database:

   ```sh
   pnpm exec wrangler d1 create taishan-sync
   ```

4. Copy the printed `database_id` into `wrangler.jsonc`, replacing
   `00000000-0000-0000-0000-000000000000`.

5. Apply the schema and deploy:

   ```sh
   pnpm db:migrate:remote
   pnpm deploy
   ```

6. In Taishan, use the deployed URL, for example:

   ```text
   https://taishan-sync.barei.cc
   ```

The Rust client supports HTTPS, so no proxy is needed.

GitHub Actions runs the Worker typecheck and tests on every push. It does not deploy the Worker or
apply remote D1 migrations; do that from `worker/` with `pnpm db:migrate:remote && pnpm deploy`.
Set `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` in the environment or repository secrets;
see the root README for token permissions.

## Tests

```sh
pnpm typecheck
pnpm test
```

The integration tests run the Worker in `workerd` with a real local D1 database and cover health,
registration, login, bearer sync, duplicate accounts, last-write-wins progress and shelf merging,
offset clamping, invalid-row filtering, session expiry, logout revocation, account-deletion
cascades, expired-session pruning, JSON body limits, and CORS preflight.

## Notes

- Accounts created on the Worker and on the Rust `taishan-sync` server are separate. There is no
  database migration between them; both implementations only share the wire protocol.
- `wrangler.jsonc` contains the production D1 `database_id`. Replace it only when deploying a
  separate database.
- Put a custom domain or workers.dev URL behind Cloudflare's TLS; the Worker only accepts HTTPS in
  production.
