import type { Context } from "hono";

export interface Bindings {
  DB: D1Database;
  WEB_ORIGINS?: string;
  SOURCE_HOSTS?: string;
  SOURCE_HEADERS?: string;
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

export interface IncomingLibraryRow {
  key: string;
  plugin_id: string;
  path: string;
  title: string;
  author?: string | null;
  cover?: string | null;
  chapter_count?: number;
  added_at?: number;
  updated_at?: number;
  in_library?: boolean;
  library_updated_at?: number;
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

export interface SyncReply {
  username: string;
  token?: string;
  progress: ProgressRow[];
  library: LibraryRow[];
  synced_at: number;
}
