import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOperationsGuard} from './native-operations-read';
import {OPERATIONS_EXISTS_HEAD} from './read-tail-r55-sources';
/** Canonical owner-version EXISTS guard shared by Operations owner writes.
 *  Source, trailing filter and key predicate are the only varying bytes; every
 *  rendering is byte-identical to the original inline literals. */
export const operationsOwnerVersionExists = (
  from: string,
  tail = '',
  predicate = 'id=? AND company_id=? AND version=?',
) => `${OPERATIONS_EXISTS_HEAD()}${from} WHERE ${predicate}${tail})`;
/** Thin read-only alias over the canonical owner-version guard for table
 *  existence probes. It delegates the rendering, so the family keeps a single
 *  definition and every r47 caller stays byte-identical. */
export const operationsTableExists = (from: string, predicate: string) =>
  operationsOwnerVersionExists(from, '', predicate);
export function operationsPolicyVersionGuard(db:SqlDatabase,key:string,step:"policy-review",id:string,companyId:string,version:number,status:"published"|"draft",creatorArgs:string[]){return nativeOperationsGuard(db,key,step,status==="published"?'operations_rd_guard_policy_version':'operations_rd_guard_policy_version_draft',[id,companyId,version,status,...creatorArgs]);}
