interface __BaseEnv_Env {
  DB: D1Database;
}

declare namespace Cloudflare {
  interface Env extends __BaseEnv_Env {}
}

interface Env extends __BaseEnv_Env {}
