import contract from './marketing-select-head.json' with {type:'json'};
import { marketingSelectHeadSql } from './select-head-sql';

/** Canonical owner-local SQL for the Marketing module-membership probes.
 * The EXISTS membership guard and the ALLOWED selection share one closed
 * modules_json predicate and a single statement token, so no duplicate SQL
 * literal remains and the owner retirement KPI keeps one statement.
 * Callers supply the alias (EXISTS) and the binds. r46: the head renders
 * through the owner-local head renderer. Fam3: the predicate forms live in
 * the native owner contract; this module fills alias slots only. */
type MarketingModuleMemberVariant = "exists" | "allowed";

const fill = (template: string, values: Record<string, string>): string =>
  template.replace(/\{([A-Za-z]+)\}/g, (_match, key: string) => values[key] ?? _match);

export function marketingModuleMemberSql(alias = "", variant: MarketingModuleMemberVariant = "exists") {
  const q = alias ? fill(contract.moduleMembershipAliasPrefix, { alias }) : "";
  const from = alias ? fill(contract.moduleMembershipAliasFrom, { alias }) : "";
  const member = fill(contract.moduleMembershipMember, { prefix: q });
  const head = variant === "allowed"
    ? fill(contract.moduleMembershipAllowedHead, { member })
    : fill(contract.moduleMembershipExistsHead, { from, prefix: q, member });
  const tail = variant === "allowed" ? contract.moduleMembershipAllowedTail : "";
  return marketingSelectHeadSql(head, tail);
}
