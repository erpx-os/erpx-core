import 'server-only';
import contract from './marketing-select-head.json' with {type:'json'};
import {marketingPurchaseUnionSql} from './marketing-purchase-union-sql';

/** Owner-local fixed source-id projection for Marketing purchase-scope reads.
 * The four source tables share one UNION ALL frame; a single admitted builder
 * emits the byte-identical statement so no duplicate projection literal
 * survives in the owner. Callers never supply raw query text.
 * Fam5: the fixed table list lives in the native owner contract; the local
 * binding keeps its name over the contract list. */
const sourceIdTables = contract.sourceIdTables;

export const marketingSourceIdsSql = (): string =>
  marketingPurchaseUnionSql(sourceIdTables.map(table => ['id', table] as const));
