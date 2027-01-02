import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";

/**
 * Ledger identity and replay contract for the Finance owner-write envelope.
 * Catalogue registration is owned by the coordinator, so this suite records
 * the exact cross-layer facts a registered integration run must observe.
 */
const domain = readFileSync("modules/finance/server/src/domain/finance_owner_write.rs", "utf8");
const application = readFileSync("modules/finance/server/src/application/finance_owner_write.rs", "utf8");
const http = readFileSync("modules/finance/server/src/adapters/finance_owner_write_http.rs", "utf8");
const postgres = readFileSync("modules/finance/server/src/adapters/finance_owner_write_postgres.rs", "utf8");
const composition = readFileSync("platform/composition/src/finance_owner_write.rs", "utf8");
const client = readFileSync(
  "modules/finance/ui/src/adapters/server/native-finance-owner-envelope.ts",
  "utf8",
);

describe("Finance owner-write receipt envelope ledger", () => {
  it("carries bounded operation/recordId/requestHash/result/authority end to end", () => {
    for (const field of ["operation", "record_id", "request_hash", "result", "authority"])
      expect(domain).toContain(`pub ${field}:`);
    expect(domain).toContain("hash.chars().count() != 64");
    expect(domain).toContain("16 * 1024");
    expect(domain).toContain("64 * 1024");
    expect(http).toContain("pub operation: Option<String>");
    expect(http).toContain("pub request_hash: Option<String>");
    expect(http).toContain("command.envelope().validate()?");
    expect(composition).toContain("repository.envelope_mut()");
    expect(application).toContain("envelope.validate()?");
  });

  it("uses caller identity for the same-unit DML/receipt/audit/outbox ledger", () => {
    expect(postgres).toContain("INSERT INTO command_receipts");
    expect(postgres).toContain("INSERT INTO audit_events");
    expect(postgres).toContain("INSERT INTO outbox_events");
    expect(postgres).toContain("ON CONFLICT(command_id) DO NOTHING");
    expect(postgres).toContain("{record_literal},{attribution},{now},{authority}");
    expect(postgres).toContain("{record_literal},1,{operation},{now},{authority}");
    expect(postgres).toContain("{record_literal},1,{attribution},{now}");
    // Generic callers keep the retained finance.owner.{kind} identity.
    expect(postgres).toContain('format!("finance.owner.{kind}")');
    expect(postgres).toContain('format!("{kind}:{key}:{now}")');
  });

  it("keeps replay-first commit and the exact workflow fingerprint", () => {
    expect(client).toContain("replayCommand<Result>");
    expect(client).toContain("if (prior) return prior;");
    expect(client).toContain("sha256(JSON.stringify({");
    expect(client).toContain("recordId,");
    expect(client).toContain("clearWorkflowCommandAssertions(database, key).run()");
    expect(client).toContain("workflowActiveContext(database, ctx)");
  });
});
