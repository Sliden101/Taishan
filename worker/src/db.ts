import type { IncomingProgressRow, ProgressRow } from "./types";
import { truncateChars } from "./auth";

const MAX_ROWS = 1_000;
const encoder = new TextEncoder();

export function cleanRows(rows: IncomingProgressRow[], device: string): ProgressRow[] {
  const now = Date.now();
  return rows
    .filter(
      (row) =>
        row.novel_id.length > 0 &&
        encoder.encode(row.novel_id).length <= 80 &&
        Number.isInteger(row.chapter) &&
        row.chapter >= 0 &&
        row.chapter <= 100_000 &&
        Number.isFinite(row.offset),
    )
    .slice(0, MAX_ROWS)
    .map((row) => {
      const updated = row.updated_at;
      return {
        novel_id: row.novel_id,
        chapter: row.chapter,
        offset: Math.min(1, Math.max(0, row.offset)),
        updated_at:
          typeof updated === "number" && Number.isInteger(updated) && updated > 0
            ? updated
            : now,
        device: truncateChars(device, 80),
      };
    });
}

export async function mergeRows(
  db: D1Database,
  username: string,
  device: string,
  rows: IncomingProgressRow[],
): Promise<void> {
  const statements = cleanRows(rows, device).map((row) =>
    db
      .prepare(
        `INSERT INTO progress (username, novel_id, chapter, offset, updated_at, device)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(username, novel_id) DO UPDATE SET
           chapter = excluded.chapter,
           offset = excluded.offset,
           updated_at = excluded.updated_at,
           device = excluded.device
         WHERE excluded.updated_at > progress.updated_at`,
      )
      .bind(
        username,
        row.novel_id,
        row.chapter,
        row.offset,
        row.updated_at,
        row.device,
      ),
  );

  for (let i = 0; i < statements.length; i += 50) {
    await db.batch(statements.slice(i, i + 50));
  }
}

export async function rowsFor(
  db: D1Database,
  username: string,
): Promise<ProgressRow[]> {
  const result = await db
    .prepare(
      `SELECT novel_id, chapter, offset, updated_at, device
       FROM progress WHERE username = ? ORDER BY novel_id`,
    )
    .bind(username)
    .all<ProgressRow>();
  return (result.results ?? []).map((row) => ({
    novel_id: row.novel_id,
    chapter: row.chapter,
    offset: row.offset,
    updated_at: row.updated_at,
    device: row.device,
  }));
}
