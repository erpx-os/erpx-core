import { existsSync, readFileSync } from "node:fs";
import { describe, expect, it, vi } from "vitest";
import { attachmentPolicy } from "@erpx/files-server/public/attachments/policy";
import { assertSanitizedEvidenceMetadata, financeOperationsAttachmentPolicies } from "@erpx/files-server/public/attachments/finance-operations-policy";
import { FinanceAttachmentFinanceFacts } from "@erpx/finance-server/public/attachments-finance-facts";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

vi.mock("@erpx/workflow-server/public/command-assertions", () => ({
  assertion: () => { throw new Error("The TypeScript attachment guard assertion was retired."); },
}));

describe("Finance, hospitality, Organization and system attachment policy", () => {
it("keeps its owner/purpose/component inventory exact and excludes projections and sensitive material", () => {
    const combinations = financeOperationsAttachmentPolicies.flatMap((policy) =>
      policy.componentKinds.map((kind) => `${policy.targetType}:${policy.purposeKey}:${kind}`),
    );
    expect(new Set(combinations).size).toBe(combinations.length);
    expect(combinations).toEqual(expect.arrayContaining([
      "finance_journal:journal_support:record",
      "finance_period:close_workpaper:action",
      "pos_sale:void_evidence:action",
      "pos_refund:refund_evidence:action",
      "pos_shift:cash_variance:action",
      "pms_guest:identity_document:record",
      "pms_task:room_photo:action",
      "pms_task:damage_photo:action",
      "pms_lost_property:handover_evidence:action",
      "pms_property:ota_reconciliation:action",
      "overtime_request:actual_evidence:action",
      "time_entry:corrected_entry_proof:action",
      "organization_node:branch_permit:record",
      "iam_review:sanitized_review_evidence:action",
      "company_release_acceptance:sanitized_release_evidence:record",
    ]));
    expect(combinations).toContain("finance_group_report:finance_support:record");
    expect(combinations.some((entry) => entry.split(":")[0]!=="finance_group_report" && /ledger|report|today|executive/i.test(entry))).toBe(false);
    for (const purpose of ["password", "private_key", "secret", "config_dump", "database_dump"])
      expect(() => attachmentPolicy("iam_review", purpose, "record")).toThrow(/not registered/i);
  });

it("rejects dangerous filenames and labels even when their generic MIME is otherwise allowed", () => {
    const policy = attachmentPolicy("iam_review", "sanitized_review_evidence", "record");
    for (const [filename, caption] of [
      ["production.env", "sanitized review"],
      ["id_rsa.pem", "review artifact"],
      ["migration.pdf", "database dump backup"],
      ["config-export.pdf", "configuration dump"],
      ["access-review.pdf", "contains passwords"],
    ] as const)
      expect(() => assertSanitizedEvidenceMetadata(policy, filename, caption)).toThrow(/must never be uploaded/i);
    expect(() => assertSanitizedEvidenceMetadata(policy, "access-review.pdf", "Identifiers redacted; sanitized findings only")).not.toThrow();
  });
});

describe("finance attachment version guard cutover (single Rust command)", () => {
  const financeTable: Record<string, string> = {
    finance_billing_correction: "finance_billing_corrections",
    finance_business_bill: "finance_business_billing_runs",
    finance_plan_edition: "finance_plan_editions",
    finance_book_rule: "finance_book_rules",
    finance_book_adjustment: "finance_book_adjustments",
    finance_bank_match_group: "finance_bank_match_groups",
    finance_collection_case: "finance_collection_cases",
    finance_business_contract: "finance_business_contracts",
    finance_recognition_run: "finance_recognition_runs",
    finance_instrument: "finance_instrument_editions",
    finance_instrument_run: "finance_instrument_runs",
    finance_asset_policy: "finance_asset_policy_editions",
    finance_asset_policy_run: "finance_asset_policy_runs",
    finance_group_report: "finance_group_report_editions",
    finance_ownership_interest: "finance_ownership_interests",
    finance_acquisition: "finance_acquisitions",
    finance_intercompany_pair: "finance_intercompany_document_pairs",
    finance_journal: "finance_journals",
    finance_bank_statement: "finance_bank_statements",
    finance_bank_transaction: "finance_bank_transactions",
    finance_period: "finance_periods",
    finance_accrual_schedule: "finance_accrual_schedules",
    finance_asset: "finance_assets",
    finance_tax_identity: "finance_tax_identities",
    finance_lease: "finance_leases",
    finance_loan: "finance_loans",
    finance_revenue_contract: "finance_revenue_contracts",
    finance_payment: "finance_payments",
    finance_refund_obligation: "finance_refund_obligations",
    finance_supplier_batch: "finance_supplier_batches",
  };

  function stubDb() {
    const prepared: string[] = [];
    const db = {
      prepare: (sql: string) => {
        prepared.push(sql);
        return {
          bind: () => ({
            first: async () => null,
            all: async () => ({ results: [], success: true, meta: { changes: 0, duration: 0 } }),
            run: async () => ({ results: [], success: true, meta: { changes: 0, duration: 0 } }),
          }),
        };
      },
    } as unknown as SqlDatabase;
    return { db, prepared };
  }

  it("keeps all 30 Finance targets plus the service targets in the Rust allow-list", () => {
    expect(Object.keys(financeTable)).toHaveLength(30);
    const source = readFileSync("modules/finance/server/src/domain/attachment_version.rs", "utf8");
    for (const targetType of Object.keys(financeTable))
      expect(source, targetType).toContain(`"${targetType}"`);
    expect(source).toContain('"invoice_payment"');
    expect(source).toContain('"supplier_bill"');
  });

  it("leaves only owner-read facts in the Finance TypeScript adapters", () => {
    const { db, prepared } = stubDb();
    expect(Object.keys(FinanceAttachmentFinanceFacts(db))).toEqual(["readOwner1"]);
    expect(prepared).toHaveLength(0);
  });

  it("deletes both dynamic UPDATE writers and the service-facts surfaces", () => {
    const facts = readFileSync("modules/finance/server/src/adapters/attachments-finance-facts.ts", "utf8");
    // The retired writer interpolated the owner table into an UPDATE
    // (`UPDATE ${item.table}`); the retained adapter authors no SQL at all and
    // binds exactly [targetId, companyId] to the native read kind.
    expect(facts).not.toContain("UPDATE");
    expect(facts).not.toContain(".prepare(");
    expect(facts).toContain("nativeFinanceReadFirst<Row>(kind, [facts.targetId, facts.companyId], db)");
    for (const file of [
      "modules/finance/server/src/adapters/attachments-service-facts.ts",
      "modules/finance/server/src/public/attachments-service-facts.ts",
    ]) expect(existsSync(file), file).toBe(false);
    const pkg = readFileSync("modules/finance/server/package.json", "utf8");
    expect(pkg).not.toContain("attachments-service-facts");
    expect(pkg).toContain('"./public/attachments-finance-facts"');
    // No live Files consumer imports the deleted service-facts adapter.
    const serviceAdapter = readFileSync("modules/files/server/src/adapters/attachments/service.ts", "utf8");
    expect(serviceAdapter).not.toContain("attachmentServiceFinanceFacts");
    expect(serviceAdapter).not.toContain("finance-server/public/attachments-service-facts");
  });

  it("pins every TypeScript read kind and target to the native Rust allow-lists", () => {
    const facts = readFileSync("modules/finance/server/src/adapters/attachments-finance-facts.ts", "utf8");
    const kinds = [...new Set(facts.match(/'finance_rd_attachment_fact_[a-z_]+'/g) ?? [])]
      .map((kind) => kind.slice(1, -1));
    expect(kinds).toHaveLength(30);
    const readSql = readFileSync("modules/finance/server/src/adapters/native_finance_read_sql.rs", "utf8");
    for (const kind of kinds) expect(readSql, kind).toContain(`"${kind}"`);
    const domain = readFileSync("modules/finance/server/src/domain/attachment_version.rs", "utf8");
    for (const targetType of Object.keys(financeTable)) {
      expect(domain, targetType).toContain(`"${targetType}"`);
      expect(facts, targetType).toContain(`${targetType}:`);
    }
    // Both service-family targets resolve to the same owner step descriptor.
    for (const targetType of ["invoice_payment", "supplier_bill"])
      expect(domain, targetType).toContain(
        `"${targetType}" => ("finance_invoices", "version", None, true, "finance.write")`,
      );
  });

  it("routes both families through the whole-command binding, failing closed without it", () => {
    const application = readFileSync("modules/files/server/src/application/attachments/service.ts", "utf8");
    expect(application).toContain('const financeVersionServiceTargets = new Set(["invoice_payment","supplier_bill"]);');
    expect(application).toContain("targetTypes.has(targetType)||financeVersionServiceTargets.has(targetType)");
    expect(application).toContain('throw ports.error(503,"FINANCE_ATTACHMENT_BINDING_UNAVAILABLE"');
    expect(application).toContain("options,financeVersionTarget");
    expect(application).toContain("if(!skipVersionGuard)guards.push(attachmentTargetVersionGuard");
    const adapter = readFileSync("modules/files/server/src/adapters/attachments/service.ts", "utf8");
    expect(adapter).toContain("bindFinanceAttachment: (actor, key, targetType, targetId, expectedVersion, linkIds, now) => nativeFinanceAttachmentBinding(");
    // The finance-operations TS unit keeps only readOwner1 for Finance; its
    // guard/step chains delegate to the other owners, never to Finance SQL.
    const policy = readFileSync("modules/files/server/src/adapters/attachments/finance-operations-policy.ts", "utf8");
    expect(policy).not.toContain("FinanceAttachmentFinanceFacts(db).versionGuard");
    expect(policy).not.toContain("FinanceAttachmentFinanceFacts(db).versionStep");
  });

  it("keeps readOwner1 fail-closed for unknown targets and unregistered purposes", () => {
    const { db, prepared } = stubDb();
    const facts = FinanceAttachmentFinanceFacts(db);
    // Retired adapter parity: reading `version` of the missing record throws
    // TypeError before any native plan runs.
    expect(() => facts.readOwner1({ companyId: "co", targetId: "x-1", targetType: "finance_unknown", purposeKey: "finance_support" }))
      .toThrow(TypeError);
    let caught: unknown;
    try {
      facts.readOwner1({ companyId: "co", targetId: "x-1", targetType: "finance_journal", purposeKey: "bogus_purpose" });
    } catch (error) { caught = error; }
    expect(caught).toMatchObject({ status: 500, code: "FINANCE_ATTACHMENT_FACT_UNREGISTERED" });
    expect(prepared).toHaveLength(0);
  });

  it("retires every TypeScript guard/step descriptor and SQL facade", () => {
    for (const file of [
      "modules/finance/server/src/adapters/native-finance-owner-write.ts",
      "modules/finance/server/src/adapters/attachments-finance-facts.ts",
    ]) {
      const source = readFileSync(file, "utf8");
      expect(source, file).not.toContain("versionGuard");
      expect(source, file).not.toContain("versionStep");
      expect(source, file).not.toContain("__nativeWrite");
      expect(source, file).not.toContain("attachment-version/guard");
      expect(source, file).not.toContain("attachment-version/step");
    }
  });
});
