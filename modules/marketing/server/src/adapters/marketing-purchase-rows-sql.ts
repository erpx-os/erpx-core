import "server-only";
import contract from './marketing-select-head.json' with {type:'json'};
import { crmMarketingCandidateSources } from "./crm-purchase-sources";
import { marketingSelectHeadSql } from "./select-head-sql";

/** Owner-local fixed witness-row projections for Marketing purchase reads.
 * The four admitted variants share one branch/department/witness frame; callers
 * pick a variant and never author query text, so no duplicate projection
 * literal survives in the owner. Each variant emits the original statement
 * byte for byte, including the captured candidate source and join ordering.
 * Fam3: the four-variant spec (scope, witness, source per variant) and the
 * head/FROM frames live in the native owner contract; this module picks the
 * variant segment only. */
const fill = (template: string, values: Record<string, string>): string =>
  template.replace(/\{([A-Za-z]+)\}/g, (_match, key: string) => values[key] ?? _match);

export const marketingPurchaseRowsSql = (
  variant: "asset" | "candidate" | "campaign" | "campaign-cost",
): string => {
  const spec = contract.purchaseRows[variant];
  const source = variant === "candidate"
    ? fill(spec.source, { candidateSources: crmMarketingCandidateSources })
    : spec.source;
  const id = variant === "campaign-cost" ? "cost" : variant;
  const head = fill(contract.purchaseRowsHead, { id, scope: spec.scope, witness: spec.witness });
  const tail = fill(contract.purchaseRowsFrom, { source });
  return marketingSelectHeadSql(head, tail);
};
