import type {
  IncomingLibraryRow,
  IncomingProgressRow,
  LibraryRow,
  ProgressRow,
} from "./types";
import { truncateChars } from "./auth";

const MAX_ROWS = 1_000;
const MAX_LIBRARY_ROWS = 1_000;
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
        Number.isFinite(row.offset) &&
        (row.updated_at === undefined ||
          (typeof row.updated_at === "number" &&
            Number.isSafeInteger(row.updated_at) &&
            row.updated_at >= 0)),
    )
    .slice(0, MAX_ROWS)
    .map((row) => {
      const updated = row.updated_at;
      const offset = Math.min(1, Math.max(0, row.offset));
      return {
        novel_id: row.novel_id,
        chapter: row.chapter,
        offset: offset === 0 ? 0 : offset,
        updated_at:
          typeof updated === "number" && Number.isSafeInteger(updated) && updated > 0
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
         WHERE excluded.updated_at > progress.updated_at
            OR (excluded.updated_at = progress.updated_at
                AND excluded.chapter > progress.chapter)
            OR (excluded.updated_at = progress.updated_at
                AND excluded.chapter = progress.chapter
                AND excluded.offset > progress.offset)`,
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

export function cleanLibraryRows(rows: IncomingLibraryRow[]): LibraryRow[] {
  const now = Date.now();
  return rows
    .filter(
      (row) =>
        typeof row.key === "string" &&
        row.key.length > 0 &&
        row.key.length <= 80 &&
        typeof row.plugin_id === "string" &&
        row.plugin_id.length > 0 &&
        row.plugin_id.length <= 64 &&
        typeof row.path === "string" &&
        row.path.length <= 2_048 &&
        typeof row.title === "string" &&
        (row.updated_at === undefined ||
          (typeof row.updated_at === "number" &&
            Number.isSafeInteger(row.updated_at) &&
            row.updated_at >= 0)) &&
        (row.library_updated_at === undefined ||
          (typeof row.library_updated_at === "number" &&
            Number.isSafeInteger(row.library_updated_at) &&
            row.library_updated_at >= 0)),
    )
    .map((row) => {
      const updated =
        typeof row.updated_at === "number" &&
        Number.isSafeInteger(row.updated_at) &&
        row.updated_at > 0
          ? row.updated_at
          : now;
      const inLibrary = row.in_library === true;
      let libraryUpdated =
        typeof row.library_updated_at === "number" &&
        Number.isSafeInteger(row.library_updated_at) &&
        row.library_updated_at > 0
          ? row.library_updated_at
          : 0;
      if (inLibrary && libraryUpdated === 0) libraryUpdated = updated;
      const added =
        typeof row.added_at === "number" &&
        Number.isSafeInteger(row.added_at) &&
        row.added_at > 0
          ? row.added_at
          : inLibrary
            ? Math.max(libraryUpdated, updated)
            : 0;
      return {
        key: row.key,
        plugin_id: row.plugin_id,
        path: row.path,
        title: truncateChars(row.title.trim(), 300),
        author:
          typeof row.author === "string" && row.author.trim()
            ? truncateChars(row.author.trim(), 200)
            : null,
        cover:
          typeof row.cover === "string" && row.cover.trim()
            ? truncateChars(row.cover.trim(), 1_024)
            : null,
        chapter_count:
          typeof row.chapter_count === "number" &&
          Number.isInteger(row.chapter_count)
            ? Math.min(100_000, Math.max(0, row.chapter_count))
            : 0,
        added_at: added,
        updated_at: updated,
        in_library: inLibrary,
        library_updated_at: libraryUpdated,
      };
    })
    .filter((row) => row.title.length > 0 && (row.in_library || row.library_updated_at > 0))
    .slice(0, MAX_LIBRARY_ROWS);
}

export async function mergeLibraryRows(
  db: D1Database,
  username: string,
  rows: IncomingLibraryRow[],
): Promise<void> {
  const statements = cleanLibraryRows(rows).map((row) =>
    db
      .prepare(
        `INSERT INTO library
           (username, key, plugin_id, path, title, author, cover,
            chapter_count, added_at, updated_at, in_library, library_updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(username, key) DO UPDATE SET
           plugin_id = CASE WHEN excluded.updated_at > library.updated_at
             THEN excluded.plugin_id ELSE library.plugin_id END,
           path = CASE WHEN excluded.updated_at > library.updated_at
             THEN excluded.path ELSE library.path END,
           title = CASE WHEN excluded.updated_at > library.updated_at
             THEN excluded.title ELSE library.title END,
           author = CASE WHEN excluded.updated_at > library.updated_at
             THEN excluded.author ELSE library.author END,
           cover = CASE WHEN excluded.updated_at > library.updated_at
             THEN excluded.cover ELSE library.cover END,
           chapter_count = CASE WHEN excluded.updated_at > library.updated_at
             THEN excluded.chapter_count ELSE library.chapter_count END,
           updated_at = CASE WHEN excluded.updated_at > library.updated_at
             THEN excluded.updated_at ELSE library.updated_at END,
           in_library = CASE WHEN excluded.library_updated_at > library.library_updated_at
             THEN excluded.in_library ELSE library.in_library END,
           added_at = CASE WHEN excluded.library_updated_at > library.library_updated_at
             THEN excluded.added_at ELSE library.added_at END,
           library_updated_at = CASE WHEN excluded.library_updated_at > library.library_updated_at
             THEN excluded.library_updated_at ELSE library.library_updated_at END`,
      )
      .bind(
        username,
        row.key,
        row.plugin_id,
        row.path,
        row.title,
        row.author,
        row.cover,
        row.chapter_count,
        row.added_at,
        row.updated_at,
        row.in_library ? 1 : 0,
        row.library_updated_at,
      ),
  );

  for (let i = 0; i < statements.length; i += 50) {
    await db.batch(statements.slice(i, i + 50));
  }
}

interface LibraryDbRow {
  key: string;
  plugin_id: string;
  path: string;
  title: string;
  author: string | null;
  cover: string | null;
  chapter_count: number;
  added_at: number;
  updated_at: number;
  in_library: number;
  library_updated_at: number;
}

export async function libraryFor(
  db: D1Database,
  username: string,
): Promise<LibraryRow[]> {
  const result = await db
    .prepare(
      `SELECT key, plugin_id, path, title, author, cover, chapter_count,
              added_at, updated_at, in_library, library_updated_at
       FROM library WHERE username = ? ORDER BY key`,
    )
    .bind(username)
    .all<LibraryDbRow>();
  return (result.results ?? []).map((row) => ({
    key: row.key,
    plugin_id: row.plugin_id,
    path: row.path,
    title: row.title,
    author: row.author,
    cover: row.cover,
    chapter_count: row.chapter_count,
    added_at: row.added_at,
    updated_at: row.updated_at,
    in_library: row.in_library === 1,
    library_updated_at: row.library_updated_at,
  }));
}
