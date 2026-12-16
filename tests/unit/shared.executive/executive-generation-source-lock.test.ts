import { describe, expect, it, vi } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { createExecutiveReportApplication } from "@erpx/platform-runtime-server/application/executive/reports";

const root = process.cwd();
const read = (path: string) => readFileSync(join(root, path), "utf8");

const sourceLock = "modules/platform-administration/server/src/adapters/executive-generation-source-lock.ts";
const sourceLockPublic = "modules/platform-administration/server/src/public/executive-generation-source-lock.ts";
const registry = "platform/runtime/server/src/adapters/native_command_sql.rs";
const platformRoute = "modules/platform-administration/server/src/adapters/platform_executive_http.rs";

describe("Platform executive generation-lock read is native", () => {
  it("deletes the last platform executive SELECT and its exports", () => {
    expect(existsSync(join(root, sourceLock))).toBe(false);
    expect(existsSync(join(root, sourceLockPublic))).toBe(false);
    expect(read("modules/platform-administration/server/package.json")).not.toContain("executive-generation-source-lock");
  });

  it("admits the retired read literal into the native statement registry", () => {
    const source = read(registry);
    expect(source).toContain('kind: "runtime_stmt_23"');
    expect(source).toContain(
      "SELECT company_id FROM engineering_verification_contexts WHERE company_id=$1 FOR SHARE",
    );
  });

  it("keeps the platform executive native route authority", () => {
    expect(read(platformRoute)).toContain('/api/v1/platform/executive');
  });
});

const actor = {
  holdingId: "holding-1", holdingSlug: "acme-co", holdingName: "Acme",
  companyId: "company-1", userId: "user-1", assignmentId: "assignment-1",
  role: "holding_owner",
  scope: { kind: "holding", holdingId: "holding-1", holdingSlug: "acme-co", holdingName: "Acme", companyId: "company-1" },
} as never;

describe("Executive report create is one scoped native statement", () => {
  it("pins the adapter and application to the atomic create kind", () => {
    const reports = read("platform/runtime/server/src/adapters/executive/reports.ts");
    expect(reports).toContain("nativeRuntimeStatement('executive_create_report', { companyId, now, actor: undefined })");
    expect(reports).not.toContain("'runtime_stmt_1'");
    expect(reports).not.toContain("'runtime_stmt_2'");
    const application = read("platform/runtime/server/src/application/executive/reports.ts");
    expect(application).toContain("repository.stageCreateReport(");
    expect(application).not.toContain("stageCreateReportEffect");
    const registry = read("platform/runtime/server/src/adapters/native_command_sql.rs");
    expect(registry).toContain('kind: "executive_create_report"');
  });

  it("commits exactly one create effect carrying the real company and clock", async () => {
    const stageCreateReport = vi.fn((...args: unknown[]) => ({ kind: "create", args }));
    const commit = vi.fn(async () => ({ id: "report-create-key" }));
    const app = createExecutiveReportApplication({
      repository: { stageCreateReport },
      clock: { now: () => 1_700_000_000_000 },
      identifiers: { next: () => "id-1" },
      commands: { commit, replay: vi.fn(async () => null) },
      requireAuthor: vi.fn(async () => {}),
      currentAuthority: vi.fn(async () => {}),
      canAuthor: vi.fn(async () => true),
      executiveEligible: vi.fn(async () => true),
      metricCatalogFor: vi.fn(async () => []),
    } as never);
    expect(await app.createReport(actor, "create-key", "Quarterly")).toEqual({ id: "report-create-key" });
    expect(stageCreateReport).toHaveBeenCalledTimes(1);
    expect(stageCreateReport).toHaveBeenCalledWith(
      "report-create-key", "company-1", "user-1", expect.any(String), expect.any(String), 1_700_000_000_000,
    );
    const calls = commit.mock.calls as unknown[][];
    expect(calls[0]?.[7]).toHaveLength(1);
    expect((calls[0]?.[7] as unknown[])[0]).toMatchObject({ kind: "create" });
  });
});


