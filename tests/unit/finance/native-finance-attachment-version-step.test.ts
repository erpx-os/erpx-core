import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { readFileSync } from "node:fs";
const { nativeRequest, replayCommand } = vi.hoisted(() => ({ nativeRequest: vi.fn(), replayCommand: vi.fn() }));
vi.mock("@erpx/platform-runtime-server/public/native-http", () => ({ nativeRequest }));
vi.mock("@erpx/workflow-server/public/commands", () => ({ replayCommand }));
import { nativeFinanceCommand, nativeFinanceCommit } from "../../../modules/finance/ui/src/adapters/server/native-finance-owner-envelope";

const src = (relative: string): string =>
  readFileSync(new URL(`../../../${relative}`, import.meta.url), "utf8");

const transport = src("modules/files/server/src/adapters/native-files-command.ts");
const ownerWrite = src("modules/finance/server/src/adapters/native-finance-owner-write.ts");
const financeFacts = src("modules/finance/server/src/adapters/attachments-finance-facts.ts");
const application = src("modules/files/server/src/application/attachments/service.ts");
const mounts = src("platform/composition/src/native_lane_mounts.rs");
const privateApi = src("platform/composition/src/private_development_api.rs");
const composition = src("platform/composition/src/finance_attachment_binding.rs");

const KEY = "ERPX_NATIVE_FINANCE_OWNER_WRITE_CONFIG";
const original = process.env[KEY];

describe("native Finance attachment binding cutover", () => {
  it("posts typed facts to the one whole-command route with no SQL or fallback", () => {
    expect(transport).toContain("export async function nativeFinanceAttachmentBinding(");
    expect(transport).toContain("/files/finance-attachment-binding");
    expect(transport).toContain("'idempotency-key': key");
    for (const header of [
      "'x-erpx-context-company': actor.companyId",
      "'x-erpx-context-user': actor.userId",
      "'x-erpx-context-assignment': actor.assignmentId",
      "'x-erpx-context-role': actor.role",
      "'x-erpx-context-scope-kind': actor.assignmentScope",
      "'x-erpx-context-permissions': permissions.join(',')",
    ]) expect(transport).toContain(header);
    for (const field of [
      "targetType: input.targetType",
      "targetId: input.targetId",
      "expectedVersion: input.expectedVersion",
      "linkIds: input.linkIds",
      "userId: actor.userId",
      "assignmentId: actor.assignmentId",
      "role: actor.role",
      "scopeKind: actor.assignmentScope",
      "now: input.now",
    ]) expect(transport).toContain(field);
    expect(transport).toMatch(/\['sql', 'statements', 'sequencing', 'plan'\]/);
    expect(transport).toMatch(/NATIVE_FILES_UNAVAILABLE/);
  });

  it("deletes the guard/step descriptors and dispatch in the Finance owner", () => {
    for (const removed of [
      "nativeFinanceAttachmentVersionGuard",
      "nativeFinanceAttachmentVersionStep",
      "dispatchGuard",
      "dispatchStep",
      "__nativeWrite",
      "finance_attachment_step",
    ]) expect(ownerWrite, removed).not.toContain(removed);
  });

  it("removes typed guard/step facts from both Finance adapters", () => {
    for (const source of [financeFacts]) {
      expect(source).not.toContain("versionGuard");
      expect(source).not.toContain("versionStep");
      expect(source).not.toContain("nativeFinanceAttachmentVersion");
    }
  });

  it("branches the Files binding service to the single native command", () => {
    expect(application).toContain("bindFinanceAttachment?(actor:WorkContext");
    expect(application).toContain("isFinanceAttachmentVersionTarget(set.target_type)");
    expect(application).toContain("tx.bindFinanceAttachment!(actor,commandId");
    expect(application).toContain("skipVersionGuard");
  });

  it("retires the separate guard/step HTTP backend and its mount", () => {
    expect(mounts).not.toContain("attachment_version_router");
    expect(mounts).not.toContain("PgAttachmentVersionBackend");
    expect(privateApi).not.toContain("attachment_version_router");
    expect(privateApi).not.toContain("PgAttachmentVersionBackend");
    expect(privateApi).toMatch(/router = router\.merge\(\s*crate::finance_attachment_binding::mounted_router\(/);
    expect(composition).toContain("FinanceVersionPort");
    expect(composition).toContain("bind_finance_attachment(connection, &port, &command).await");
    expect(composition).toContain("assert_attachment_version(");
    expect(composition).toContain("bump_attachment_version(");
  });

  it("propagates retryable Persistence errors through the unit without flattening", () => {
    expect(composition).toContain("bind_finance_attachment(connection, &port, &command).await");
    expect(composition).not.toContain("execute_on_unit");
    expect(composition).not.toContain("unit_error");
    expect(composition).toContain("PgTransactionError::Business(error) => error");
    expect(composition).toContain("PgTransactionError::Persistence(error)");
    expect(composition).toMatch(/PgTransactionError::Persistence\(error\) => \{[\s\S]*?unavailable\(\)\s*\}/);
  });
});

describe("native Finance owner-write receipt envelope", () => {
  const actor = {
    holdingId: "h001",
    holdingSlug: "acme",
    companyId: "company-1",
    userId: "user-1",
    assignmentId: "assignment-1",
    role: "finance_approver",
    branchId: null,
    departmentId: null,
    authority: { revision: 1, assignmentVersion: 2 },
    iam: { roles: ["finance_approver"] },
  } as never;
  const receipt = {
    operation: "money.preference.set",
    recordId: "company-1:user-1",
    requestHash: "a".repeat(64),
    result: { currency: "THB" },
    authority: { companyId: "company-1", role: "finance_approver" },
  } as const;

  function reply(result: unknown = receipt.result) {
    return new Response(
      JSON.stringify({
        data: {
          ok: true,
          kind: "currency_preference_insert",
          rows: 1,
          result,
          sequencing: { sql: "SELECT 1", values: [] },
        },
      }),
      { status: 200, headers: { "content-type": "application/json" } },
    );
  }

  beforeEach(() => {
    nativeRequest.mockReset();
    replayCommand.mockReset();
  });

  afterEach(() => {
    if (original === undefined) delete process.env[KEY];
    else process.env[KEY] = original;
  });

  it("posts the exact operation, record, fingerprint, result and authority", async () => {
    process.env[KEY] = JSON.stringify({
      privateBaseUrl: "http://127.0.0.1:4100",
      timeoutMs: 1000,
      holdings: [{ origin: "https://acme.jesadakorn.com", holdingSlug: "acme", holdingId: "h001" }],
    });
    nativeRequest.mockResolvedValueOnce(reply());
    const { result } = await nativeFinanceCommand(
      { prepare: (sql: string) => ({ bind: () => ({ run: async () => ({ success: true }) }) }) } as never,
      actor,
      "currency_preference_insert",
      ["company-1", "user-1", "THB", 1],
      "money-preference-key",
      receipt,
      77,
    );
    expect(result).toEqual(receipt.result);
    const [url, init] = nativeRequest.mock.calls[0]! as unknown as [URL, Record<string, unknown>];
    expect(String(url)).toBe("http://127.0.0.1:4100/api/v1/holdings/acme/finance/owner-write");
    const headers = init.headers as Record<string, string>;
    expect(headers["idempotency-key"]).toBe("money-preference-key");
    expect(headers["x-erpx-context-company"]).toBe("company-1");
    expect(JSON.parse(init.body as string)).toEqual({
      kind: "currency_preference_insert",
      values: ["company-1", "user-1", "THB", 1],
      now: 77,
      ...receipt,
    });
  });

  it("rejects an unbounded envelope before any transport call", async () => {
    process.env[KEY] = JSON.stringify({
      privateBaseUrl: "http://127.0.0.1:4100",
      timeoutMs: 1000,
      holdings: [{ origin: "https://acme.jesadakorn.com", holdingSlug: "acme", holdingId: "h001" }],
    });
    const db = { prepare: () => ({ bind: () => ({ run: async () => ({ success: true }) }) }) } as never;
    for (const bad of [
      { ...receipt, requestHash: "short" },
      { ...receipt, operation: "bad operation" },
      { ...receipt, authority: [] as unknown as Record<string, unknown> },
      { ...receipt, result: { blob: "x".repeat(64 * 1024 + 1) } },
    ]) {
      await expect(
        nativeFinanceCommand(db, actor, "currency_preference_insert", ["a"], "money-key-1", bad),
      ).rejects.toThrow("The native Finance owner write is unavailable.");
    }
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it("rejects a receipt that does not match the requested result", async () => {
    process.env[KEY] = JSON.stringify({
      privateBaseUrl: "http://127.0.0.1:4100",
      timeoutMs: 1000,
      holdings: [{ origin: "https://acme.jesadakorn.com", holdingSlug: "acme", holdingId: "h001" }],
    });
    nativeRequest.mockResolvedValueOnce(reply({ currency: "USD" }));
    await expect(
      nativeFinanceCommand(
        { prepare: () => ({ bind: () => ({ run: async () => ({ success: true }) }) }) } as never,
        actor,
        "currency_preference_insert",
        ["a"],
        "money-key-2",
        receipt,
      ),
    ).rejects.toMatchObject({ code: "FINANCE_OWNER_WRITE_RECEIPT_INVALID" });
  });

  it("replays the stored result before opening the native unit", async () => {
    process.env[KEY] = JSON.stringify({
      privateBaseUrl: "http://127.0.0.1:4100",
      timeoutMs: 1000,
      holdings: [{ origin: "https://acme.jesadakorn.com", holdingSlug: "acme", holdingId: "h001" }],
    });
    replayCommand.mockResolvedValueOnce({ currency: "KWD" });
    const native = await nativeFinanceCommit(
      { prepare: () => ({ bind: () => ({ run: async () => ({ success: true }) }) }) } as never,
      actor,
      "money-preference-replay",
      "money.preference.set",
      { currency: "KWD" },
      "company-1:user-1",
      1,
      { currency: "KWD" },
      "currency_preference_insert",
      ["company-1", "user-1", "KWD", 1],
    );
    expect(native).toEqual({ currency: "KWD" });
    expect(replayCommand).toHaveBeenCalledTimes(1);
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it("cuts all three money sites to allow-listed native kinds without TS executeCommand", () => {
    const source = readFileSync("modules/finance/server/src/adapters/company-money.ts", "utf8");
    expect(source).not.toContain("executeCommand");
    for (const kind of ["currency_preference_insert", "fx_rate_insert", "currency_scale_insert"])
      expect(source).toContain(`'${kind}'`);
    expect(source.match(/nativeFinanceCommit\(/g)).toHaveLength(3);
  });
});
