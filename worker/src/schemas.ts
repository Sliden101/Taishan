import { z } from "zod";

export const progressRowSchema = z.object({
  novel_id: z.string(),
  chapter: z.number().int().min(0).max(100_000),
  offset: z.number().finite(),
  updated_at: z.number().int().min(0).optional(),
  device: z.string().optional(),
});

export const libraryRowSchema = z.object({
  key: z.string().min(1).max(80),
  plugin_id: z.string().min(1).max(64),
  path: z.string().max(2_048),
  title: z.string().min(1).max(300),
  author: z.string().max(200).nullable().optional(),
  cover: z.string().max(1_024).nullable().optional(),
  chapter_count: z.number().int().min(0).max(100_000).optional(),
  added_at: z.number().int().min(0).optional(),
  updated_at: z.number().int().min(0).optional(),
  in_library: z.boolean().optional(),
  library_updated_at: z.number().int().min(0).optional(),
});

/// Request payload rows, inferred so validation and handler types cannot drift.
export type IncomingProgressRow = z.infer<typeof progressRowSchema>;

export type IncomingLibraryRow = z.infer<typeof libraryRowSchema>;

export const authSchema = z.object({
  username: z.string(),
  verifier: z.string(),
  salt: z.string().nullable().optional(),
  device: z.string().optional(),
  progress: z.array(progressRowSchema).max(1_000).optional(),
  library: z.array(libraryRowSchema).max(1_000).optional(),
});

export const syncSchema = z.object({
  device: z.string().optional(),
  progress: z.array(progressRowSchema).max(1_000).optional(),
  library: z.array(libraryRowSchema).max(1_000).optional(),
});

export const bearerHeadersSchema = z.object({
  authorization: z.string().optional(),
});

export const okSchema = z.object({ ok: z.literal(true) });

export const saltSchema = z.object({ username: z.string() });

export const saltReplySchema = z.object({
  salt: z.string(),
  kdf: z.string(),
});

export const replySchema = z.object({
  username: z.string(),
  token: z.string().optional(),
  progress: z.array(progressRowSchema),
  library: z.array(libraryRowSchema),
  synced_at: z.number().int(),
});

export const errorSchema = z.object({ error: z.string() });
