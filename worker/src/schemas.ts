import { z } from "zod";

export const progressRowSchema = z.object({
  novel_id: z.string(),
  chapter: z.number().int().min(0).max(100_000),
  offset: z.number().finite(),
  updated_at: z.number().int().min(0).optional(),
  device: z.string().optional(),
});

export const authSchema = z.object({
  username: z.string(),
  verifier: z.string(),
  salt: z.string().nullable().optional(),
  device: z.string().optional(),
  progress: z.array(progressRowSchema).max(1_000).optional(),
});

export const syncSchema = z.object({
  device: z.string().optional(),
  progress: z.array(progressRowSchema).max(1_000).optional(),
});

export const saltSchema = z.object({ username: z.string() });

export const saltReplySchema = z.object({
  salt: z.string(),
  kdf: z.string(),
});

export const replySchema = z.object({
  username: z.string(),
  token: z.string().optional(),
  progress: z.array(progressRowSchema),
  synced_at: z.number().int(),
});

export const errorSchema = z.object({ error: z.string() });
