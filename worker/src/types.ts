import type { Context } from "hono";

export interface Bindings {
  DB: D1Database;
}

export type AppContext = Context<{ Bindings: Bindings }>;

export interface IncomingProgressRow {
  novel_id: string;
  chapter: number;
  offset: number;
  updated_at?: number;
  device?: string;
}

export interface ProgressRow {
  novel_id: string;
  chapter: number;
  offset: number;
  updated_at: number;
  device: string;
}

export interface SyncReply {
  username: string;
  token?: string;
  progress: ProgressRow[];
  synced_at: number;
}
