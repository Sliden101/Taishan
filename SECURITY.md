# Security policy

## Reporting a vulnerability

Do not report security vulnerabilities through public issues or pull requests. Use GitHub private
vulnerability reporting:

<https://github.com/Sliden101/Taishan/security/advisories/new>

Include the affected version, the component (desktop reader, sync server, Worker, web reader,
Android shell, catalog, or plugin host), reproduction steps, and any proof of concept. You should
receive an acknowledgement through the advisory thread; please allow time for a fix and coordinated
disclosure before publishing details.

## Supported releases

Taishan is a 0.1.0 public beta. Security fixes target the latest tagged release and the current
`main` branch. Older pre-release builds are not maintained separately. The hosted deployments at
`taishan.barei.cc` and `taishan-sync.barei.cc` follow the current repository state; users who
self-host should track the latest release.

## Trust model

- **Native source plugins are arbitrary native code.** Taishan installs the bundled plugin
  executables shipped beside a release binary on first run, and executes plugin binaries you
  install. The stdin/stdout process boundary isolates crashes and malformed answers, not malicious
  code. Install only repositories you trust. The curated catalog and web index are discovery lists
  and validation signals, not security audits.
- **Browser sources** run as WebAssembly in a Worker and fetch through the configured fetch proxy.
  The Worker allowlist limits which hosts a bundled browser source can reach; treat installed
  source manifests and the deployed proxy as part of your trust boundary.
- **Use TLS for sync.** The client derives an Argon2id verifier (64 MiB, 3 passes) locally and sends
  only that verifier to the sync server. The verifier is password-equivalent on the wire, so TLS is
  required before exposing `taishan-sync` beyond loopback. On Cloudflare, HTTPS terminates at the
  edge. Servers store only SHA-256 hashes of the verifier and of bearer tokens.
- **Secrets and keystores are not committed.** The Android release keystore, store/key passwords,
  Cloudflare API tokens, and account data are supplied through environment variables, GitHub
  secrets, or external files. Do not commit keystores, `taishan-sync.json`, or real user profiles.

## Accounts and authentication

- Reading is local-first and needs no account. Registration is open on the hosted deployments;
  passwords require at least 8 characters.
- Sessions use random 256-bit bearer tokens and expire 30 days after issue. Signing out revokes
  the presented session, and deleting an account removes its synced rows, sessions, and progress.
  Revocation and expiry also apply to the Worker fetch proxy.
- Chapter lists and plugin binaries are not uploaded to sync; they are fetched from sources when a
  story is opened.
- Account sync contains reading progress and shelf metadata, not credentials for source sites. If
  you self-host, protect the server's data file and restrict browser origins with
  `TAISHAN_SYNC_ORIGINS`.
- The Android shell loads the hosted reader over HTTPS and verifies Digital Asset Links for
  full-screen mode. An asset-links mismatch can affect app presentation but does not bypass TLS.

## Dependencies and service hardening

Rune is pinned by `scripts/ci-rune.sh` with app patches in `patches/`. Keep both updated through
normal review. For self-hosted Worker deployments, configure edge rate limiting on auth and sync
endpoints as described in [worker/README.md](worker/README.md), and restrict `WEB_ORIGINS` to the
origins you serve.
