import { existsSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const read = (rel: string) => readFileSync(new URL(rel, import.meta.url), "utf8");
const present = (rel: string) => existsSync(new URL(rel, import.meta.url));

describe("Manual draft TS retirement (Rust owner successor)", () => {
  it("pins the Rust manual-draft edit owner and the absent TS application and domain files", () => {
    const rust = read("../../../modules/finance/server/src/adapters/postgres_manual_draft_edit.rs");
    expect(rust).toContain("struct CapturedManualDraftEdit");
    expect(rust).toContain("struct AppliedManualDraftEdit");
    expect(rust).toContain("MANUAL_DRAFT_CHANGED");
    const provenance = read("../../../modules/finance/server/src/adapters/postgres_manual_draft_provenance.rs");
    expect(provenance).toContain("CurrentManualDraftProvenance");
    expect(present("../../../modules/finance/server/src/application/manual-drafts.ts")).toBe(false);
    expect(present("../../../modules/finance/server/src/domain/manual-drafts.ts")).toBe(false);
  });
});
