import { existsSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

/**
 * The TypeScript customer timeline directory/read transport was deleted
 * after the native customer-timeline route mount. The retained public
 * surface is type-only; the native owner serves directory and timeline
 * reads through the registered read-plan kinds. This file pins that
 * fail-closed boundary instead of the retired direct-database reads.
 */
const src = new URL("../../../modules/customer-360/server/src/", import.meta.url);

it("the deleted TypeScript timeline transports stay absent", () => {
  for (const retired of [
    "adapters/timeline.ts",
    "application/timeline.ts",
    "adapters/portal.ts",
    "application/portal.ts",
    "public/customer-portal.ts",
  ]) expect(existsSync(new URL(retired, src)), retired).toBe(false);
});

it("the public customer-timeline surface is type-only with no runtime directory or timeline readers", async () => {
  const surface = readFileSync(new URL("public/customer-timeline.ts", src), "utf8");
  expect(surface).toContain("export type { CustomerActivityItem }");
  expect(surface).not.toContain("CustomerTimelineItem");
  expect(surface).not.toMatch(/export\s+(async\s+)?(function|const|let|var|class)\b/);
  const mod = await import("@erpx/customer-360-server/public/customer-timeline");
  expect(Object.keys(mod)).not.toContain("customerDirectory");
  expect(Object.keys(mod)).not.toContain("customerTimeline");
});

it("the native read bridge registers the directory, visible-customer and events kind families", () => {
  const bridge = readFileSync(new URL("adapters/native-customer-360-read.ts", src), "utf8");
  expect(bridge).not.toContain('rdSeq('); // family-2 retired; live bridge/registry residue pinned instead
  expect(bridge).toContain("export function nativeC360ReadStatement(");
  expect(bridge).toContain("const RD_PORTAL_PACKAGE_OBLIGATIONS = 'c360_rd_portal_package_obligations';");
  const rust = readFileSync(new URL("adapters/native_360_read_sql.rs", src), "utf8");
  expect(rust).not.toContain('pub const RD_TIMELINE_DIRECTORY_1'); // family-2 retired
  expect(rust).not.toContain('pub const RD_TIMELINE_EVENTS_32'); // family-2 retired
  expect(rust).toContain('"c360_rd_timeline_events_32"'); // tombstone pin
  expect(rust).toContain('pub const RD_PORTAL_PACKAGE_OBLIGATIONS');
  expect(existsSync(new URL("public/customer_timeline_http.rs", src))).toBe(true);
});
