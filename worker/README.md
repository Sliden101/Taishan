# Taishan Sync on Cloudflare Workers

A protocol-compatible implementation of `taishan-sync` for a free Cloudflare Workers + D1
deployment. It stores reading progress and the shelf: membership plus lightweight story metadata.
The Rust client can point at either the local server or this Worker; both speak the same
`/api/salt`, `/api/register`, `/api/login`, and `/api/sync` JSON protocol.

## Free-plan fit

- **Workers Free:** 100,000 requests/day and 10 ms CPU per request.
- **D1 Free:** 5 GB storage and daily read/write allowances.
- Password hardening is client-side: Taishan fetches a per-account salt and derives an Argon2id
  verifier (64 MiB, 3 passes) on the device. The Worker only hashes that verifier with SHA-256, so
  it does no memory-hard KDF and fits the free CPU budget.
- Bearer tokens are random 256-bit values. Only their SHA-256 hashes are stored.
- The verifier is password-equivalent on the wire. Always use HTTPS in production.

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
offset clamping, and invalid-row filtering.

## Notes

- Accounts created on the Worker and on the Rust `taishan-sync` server are separate. There is no
  database migration between them; both implementations only share the wire protocol.
- `wrangler.jsonc` contains the production D1 `database_id`. Replace it only when deploying a
  separate database.
- Put a custom domain or workers.dev URL behind Cloudflare's TLS; the Worker only accepts HTTPS in
  production.
