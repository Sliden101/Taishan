import { SELF } from "cloudflare:test";
import { describe, expect, it } from "vitest";

const base = "https://taishan.test";

describe("cover proxy", () => {
  it("rejects sources that are not configured", async () => {
    const response = await SELF.fetch(
      `${base}/api/cover?source=unknown&url=${encodeURIComponent("https://example.com/c.jpg")}`,
    );
    expect(response.status).toBe(403);
  });

  it("rejects non-HTTPS, local, and unlisted hosts before fetching", async () => {
    for (const url of [
      "http://cdn.asurascans.com/c.jpg",
      "https://127.0.0.1/c.jpg",
      "https://example.com/c.jpg",
    ]) {
      const response = await SELF.fetch(
        `${base}/api/cover?source=asurascans&url=${encodeURIComponent(url)}`,
      );
      expect(response.status, url).toBe(400);
    }
  });

  it("requires both a source and a URL", async () => {
    const missing = await SELF.fetch(`${base}/api/cover?source=asurascans`);
    expect(missing.status).toBe(400);
  });
});
