import { describe, expect, it } from "vitest";
import { sourcePolicy } from "../src/source-policy";

// Kept in step with the native test in src/covers.rs: both paths assert the same source
// entries from source-policy.json.
describe("cover source policy", () => {
  it("keeps the host allowlists for every proxied source", () => {
    for (const [source, hosts] of [
      ["novelhi", ["novelhi.com", "img.novelhi.com"]],
      ["asurascans", ["api.asurascans.com", "asurascans.com", "cdn.asurascans.com"]],
      ["novelbin", ["novelbin.xyz", "boxnovela.b-cdn.net"]],
      ["novelbuddy", ["novelbuddy.me", "api.novelbuddy.me"]],
      [
        "royalroad",
        ["www.royalroad.com", "royalroad.com", "www.royalroadcdn.com", "royalroadcdn.com"],
      ],
      ["scribblehub", ["www.scribblehub.com", "scribblehub.com", "cdn.scribblehub.com"]],
      [
        "asianhobbyist",
        ["www.asianhobbyist.com", "asianhobbyist.com", "cdn.novelupdates.com"],
      ],
    ] as const) {
      expect(sourcePolicy(source)?.hosts, source).toEqual(hosts);
    }
  });

  it("keeps the source headers shared with the native cover fetch", () => {
    for (const [source, name, value] of [
      ["novelhi", "Referer", "https://novelhi.com/"],
      ["asurascans", "Referer", "https://asurascans.com/"],
      ["asurascans", "Origin", "https://asurascans.com"],
      ["novelbin", "Referer", "https://novelbin.xyz/"],
      ["novelbin", "Origin", "https://novelbin.xyz"],
      ["novelbuddy", "Referer", "https://novelbuddy.me/"],
      ["royalroad", "Referer", "https://www.royalroad.com/"],
      ["scribblehub", "Referer", "https://www.scribblehub.com/"],
      ["asianhobbyist", "Referer", "https://www.asianhobbyist.com/"],
    ] as const) {
      expect(sourcePolicy(source)?.headers[name], `${source} ${name}`).toBe(value);
    }
  });

  it("does not gate sources that need no headers", () => {
    expect(sourcePolicy("novelhall")?.headers).toEqual({});
    expect(sourcePolicy("skythewoodtranslations")?.headers).toEqual({});
    expect(sourcePolicy("unknown")).toBeNull();
  });
});
