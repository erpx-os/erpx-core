import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const BRIDGES = [
  "modules/ecommerce/server/src/adapters/native-wave2.ts",
  "modules/ecommerce/server/src/adapters/native-detail-links/client.ts",
  "modules/ecommerce/server/src/adapters/native-exec-metric/client.ts",
  "modules/ecommerce/server/src/adapters/native-lane-39/client.ts",
];

describe("native ecommerce bridges export no consts", () => {
  it("pins absence of exported consts in every bridge file", () => {
    for (const rel of BRIDGES) {
      const src = readFileSync(resolve(process.cwd(), rel), "utf8");
      expect(src, rel).not.toMatch(/^\s*export\s+(const|let|var)\b/m);
      expect(src, rel).not.toMatch(/^\s*export\s*\{/m);
      expect(src, rel).not.toMatch(/^\s*export\s+default\b/m);
    }
  });
});
