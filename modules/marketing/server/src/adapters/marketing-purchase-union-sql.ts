import 'server-only';
import contract from './marketing-select-head.json' with {type:'json'};
import { marketingSelectHeadSql } from './select-head-sql';

/** Owner-local four-arm purchase source union. Callers pass the admitted
 * [projection, from] arms; each arm renders its exact statement on the shared
 * selection head and this builder keeps the ` UNION ALL ` join in the caller,
 * so no duplicate arm literal survives in the owner.
 * Fam5: the FROM tail and separator live in the native owner contract; this
 * module fills the from slot only. */
const fill = (template: string, values: Record<string, string>): string =>
  template.replace(/\{([A-Za-z]+)\}/g, (_match, key: string) => values[key] ?? _match);
export const marketingPurchaseUnionSql = (
  arms: readonly (readonly [string, string])[],
): string => arms.map(([projection, from]) => marketingSelectHeadSql(projection, fill(contract.purchaseUnionFrom, {from}))).join(contract.purchaseUnionSeparator);
