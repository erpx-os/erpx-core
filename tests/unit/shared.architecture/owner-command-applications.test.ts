import { existsSync } from "node:fs";
import { describe, expect, test } from "vitest";
import { createUsagePeriodApplication } from "@erpx/commercial-server/application/usage";
import { platformUsageItems, type UsageItem } from "@erpx/commercial-server/domain/usage";
import { agentSourceAllowed } from "@erpx/agent-server/domain/source-policy";

describe("owner time and Agent source policies", () => {
  test("uses the injected clock and Bangkok month boundary", () => {
    const now = Date.parse("2026-09-30T17:00:00.000Z");
    const select = createUsagePeriodApplication({ now: () => now });
    expect(select(null)).toMatchObject({ month: "2026-10", start: now, end: now + 1 });
    expect(() => select("2026-11")).toThrow("Choose this month or an earlier month");
    expect(() => select("2026-13")).toThrow();
  });
  test("preserves grouped platform usage quantities and source projections", () => {
    const base: UsageItem = { id: "source-1", holdingId: "holding", companyId: "company", companyName: "Company", branchId: null, branchName: null, type: "ai", quantity: 10, unit: "tokens", period: "2026-10", source: "private title", pricingStatus: "unpriced", estimatedSatang: null, inputTokens: 4, outputTokens: 6, occurredAt: 100 };
    const grouped = platformUsageItems([base, { ...base, id: "source-2", quantity: 20, inputTokens: 8, outputTokens: 12 }]);
    expect(grouped).toHaveLength(1);
    expect(grouped[0]).toMatchObject({ quantity: 30, inputTokens: 12, outputTokens: 18, source: "AI provider", occurredAt: undefined });
    expect(base.quantity).toBe(10);
  });
  test("Agent source scope uses segment and query boundaries", () => {
    expect(agentSourceAllowed("/work/item", ["/work"])).toBe(true);
    expect(agentSourceAllowed("/work?queue=todo", ["/work"])).toBe(true);
    expect(agentSourceAllowed("/workforce", ["/work"])).toBe(false);
    expect(agentSourceAllowed("/work?queue=done", ["/work?queue=todo"])).toBe(false);
    expect(agentSourceAllowed("/other", ["/"])).toBe(true);
  });
});
describe("Benefits owner application",()=>{
 test("retired TS benefits application stays absent (native workspace owns reads)",()=>{
  expect(existsSync(new URL("../../../modules/benefits/server/src/application/benefits.ts",import.meta.url))).toBe(false);
 });
});
