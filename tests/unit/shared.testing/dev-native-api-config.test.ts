import { describe, expect, it } from "vitest";
import {
  derivedFinanceJournalLists,
  financeJournalHoldingIds,
} from "../../../scripts/local/dev-native-api-config";

describe("financeJournalHoldingIds", () => {
  it("collects unique string holding ids in order", () => {
    expect(
      financeJournalHoldingIds([
        { holdingId: "h001", companyId: "acme-co" },
        { holdingId: "h002", companyId: "northstar-co" },
        { holdingId: "h001", companyId: "beacon-co" },
        { companyId: "no-id" },
        "junk",
        null,
      ]),
    ).toEqual(["h001", "h002"]);
  });

  it("returns empty for non-array input", () => {
    expect(financeJournalHoldingIds(undefined)).toEqual([]);
    expect(financeJournalHoldingIds({ holdingId: "h001" })).toEqual([]);
  });
});

describe("derivedFinanceJournalLists", () => {
  it("derives every missing finance list from journal reads", () => {
    expect(
      derivedFinanceJournalLists({
        financeJournalReads: [
          { holdingId: "h001", companyId: "acme-co" },
          { holdingId: "h002", companyId: "northstar-co" },
        ],
      }),
    ).toEqual({
      financeJournalPosts: ["h001", "h002"],
      financeJournalReversals: ["h001", "h002"],
      financeJournalEdits: ["h001", "h002"],
      financeFieldServiceInvoiceReads: ["h001", "h002"],
    });
  });

  it("keeps explicit lists unchanged", () => {
    expect(
      derivedFinanceJournalLists({
        financeJournalReads: [{ holdingId: "h001", companyId: "acme-co" }],
        financeJournalPosts: [],
        financeJournalReversals: ["h009"],
      }),
    ).toEqual({
      financeJournalEdits: ["h001"],
      financeFieldServiceInvoiceReads: ["h001"],
    });
  });

  it("limits reversals and edits to single-company holdings", () => {
    expect(
      derivedFinanceJournalLists({
        financeJournalReads: [
          { holdingId: "h001", companyId: "acme-co" },
          { holdingId: "h001", companyId: "beacon-co" },
          { holdingId: "h002", companyId: "northstar-co" },
        ],
      }),
    ).toEqual({
      financeJournalPosts: ["h001", "h002"],
      financeJournalReversals: ["h002"],
      financeJournalEdits: ["h002"],
      financeFieldServiceInvoiceReads: ["h001", "h002"],
    });
  });

  it("derives nothing without journal reads", () => {
    expect(derivedFinanceJournalLists({})).toEqual({});
    expect(derivedFinanceJournalLists({ financeJournalReads: [] })).toEqual({});
  });
});
