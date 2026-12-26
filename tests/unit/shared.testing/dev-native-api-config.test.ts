import { describe, expect, it } from "vitest";
import {
  derivedFinanceJournalLists,
  derivedWebBundleDir,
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

describe("derivedWebBundleDir", () => {
  it("keeps an explicitly configured bundle dir", () => {
    expect(
      derivedWebBundleDir({ webBundleDir: "/configured/bundle" }, ["/candidate/a"]),
    ).toEqual("/configured/bundle");
  });

  it("picks the first existing candidate when unset", () => {
    expect(derivedWebBundleDir({}, ["/candidate/a", "/candidate/b"])).toEqual(
      "/candidate/a",
    );
    expect(derivedWebBundleDir({ webBundleDir: "" }, ["/candidate/b"])).toEqual(
      "/candidate/b",
    );
    expect(derivedWebBundleDir({ webBundleDir: 42 }, ["/candidate/b"])).toEqual(
      "/candidate/b",
    );
  });

  it("returns undefined without a configured dir or candidates", () => {
    expect(derivedWebBundleDir({}, [])).toEqual(undefined);
    expect(derivedWebBundleDir({ webBundleDir: "" }, [])).toEqual(undefined);
  });
});
