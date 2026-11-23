import { env } from "cloudflare:test";
import { describe, expect, it } from "vitest";

import order from "../../fixtures/sync-order.json";
import { mergeRows, rowsFor } from "../src/db";

interface PlaceRow {
  chapter: number;
  offset: number;
  updated_at: number;
  device: string;
}

interface OrderCase {
  name: string;
  stored: PlaceRow;
  incoming: PlaceRow;
  winner: "stored" | "incoming";
}

describe("shared sync row order", () => {
  for (const testCase of order.cases as OrderCase[]) {
    it(testCase.name, async () => {
      const username = `order-${Date.now()}-${Math.random().toString(16).slice(2)}`;
      await env.DB.prepare(
        `INSERT INTO users (username, salt, kdf, verifier_hash, created_at)
         VALUES (?, ?, ?, ?, ?)`,
      )
        .bind(
          username,
          "b".repeat(32),
          "argon2id-v1",
          "a".repeat(64),
          Date.now(),
        )
        .run();

      const novel = "fixture-novel";
      await mergeRows(env.DB, username, testCase.stored.device, [
        { novel_id: novel, ...testCase.stored },
      ]);
      await mergeRows(env.DB, username, testCase.incoming.device, [
        { novel_id: novel, ...testCase.incoming },
      ]);

      const rows = await rowsFor(env.DB, username);
      expect(rows).toHaveLength(1);
      const expected =
        testCase.winner === "incoming" ? testCase.incoming : testCase.stored;
      expect(rows[0]).toMatchObject({
        novel_id: novel,
        chapter: expected.chapter,
        offset: expected.offset,
        updated_at: expected.updated_at,
        device: expected.device,
      });
    });
  }
});
