import type { Context } from "hono";

export interface Bindings {
  DB: D1Database;
  WEB_ORIGINS?: string;
}

export type AppContext = Context<{ Bindings: Bindings }>;

/// Request payload rows, derived from the Zod schemas so validation and types cannot drift.
export type { IncomingLibraryRow, IncomingProgressRow } from "./schemas";

export interface ProgressRow {
  novel_id: string;
  chapter: number;
  offset: number;
  updated_at: number;
  device: string;
}

export interface LibraryRow {
  key: string;
  plugin_id: string;
  path: string;
  title: string;
  author: string | null;
  cover: string | null;
  chapter_count: number;
  added_at: number;
  updated_at: number;
  in_library: boolean;
  library_updated_at: number;
}
