import contract from './marketing-select-head.json' with {type:'json'};
import {assignmentReadSql} from '@erpx/identity-access-server/public/record-source-authority';
import {marketingSourceRowGuardSql} from './attachment-owner-version-guard';
import {marketingSelectHeadSql} from './select-head-sql';
/** Canonical owner-local record-scope authority witness predicate (r44).
 * The owner-local witness shares the byte-identical EXISTS source-row head with
 * the admitted guard builder; callers supply source/authority aliases and the
 * two COALESCE placeholders keep each caller's bind order. The one remaining
 * statement token is the owner-owned scope tuple; no caller SQL crosses this
 * boundary. FOR SHARE locks, command_receipts settlement and native read ports
 * stay untouched. Fam3: the scope tuple and wrapper frame live in the native
 * owner contract; this module fills source/authority slots only. */
const fill = (template: string, values: Record<string, string>): string =>
  template.replace(/\{([A-Za-z]+)\}/g, (_match, key: string) => values[key] ?? _match);

export const marketingRecordScopeAuthoritySql=async(source:string,authority:string)=>marketingSourceRowGuardSql(
  fill(contract.recordScopeAuthority,{scope:marketingSelectHeadSql(fill(contract.recordScopeTuple,{source})),authority}),
  await assignmentReadSql(authority,'records.read'),
);
