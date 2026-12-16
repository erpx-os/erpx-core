import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFinanceLockEffect} from './native-finance-lock';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import { salesGoodsPostingFinanceState } from '@erpx/finance-server/adapters/sales-goods-posting-setup';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
/** Existing Company Finance authority, independently of personal module lists.
 * This closed constructor never buys or discovers the Finance management UI. */
export async function requireManufacturingPostingFinanceAuthority(database:SqlDatabase,actor:WorkContext,permission:'finance.read'|'finance.write'|'finance.approve'='finance.write'){
 requirePermission(actor,'finance.read');requirePermission(actor,permission);
 if(actor.beta||actor.scope.kind!=='holding'||actor.branchId||actor.departmentId)throw new ApiError(403,'COMPANY_FINANCE_REQUIRED','Use a current Company Finance assignment for initial production posting configuration.');
 const current=await requireQueuedCommandAuthority(database,actor,permission);requirePermission(current,'finance.read');
 if(current.beta||current.scope.kind!=='holding'||current.branchId||current.departmentId||current.companyId!==actor.companyId)throw new ApiError(403,'COMPANY_FINANCE_REQUIRED','Use a current Company Finance assignment.');
 for(const feature of ['manufacturing','inventory','finance'] as const)await assertProductionModuleEnabled(database,actor.companyId,feature);
 return current;
}
// Reuse the complete original Finance-owned nine-role and independently
// approved Sales-default/service-history proof without requiring Sales purchase.
export {salesGoodsPostingFinanceState as manufacturingPostingFinanceState} from '@erpx/finance-server/adapters/sales-goods-posting-setup';
/** Current shared reader order; only Finance-owned sources are declared here. */
export function manufacturingPostingFinanceReadLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_posting_setup_read_share',[],database)];}
