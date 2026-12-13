import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-command-boundary';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativeSalesReadRows} from './native-sales-read';
type Controls={newWork:boolean;settleExisting:boolean;history:boolean;revision:string};
function companyScope(actor:WorkContext){if(actor.branchId||actor.departmentId)throw new ApiError(403,'COMPANY_PRICING_SCOPE_REQUIRED','Use a Company sales assignment to manage price lists.');}
async function authority(_database:SqlDatabase,actor:WorkContext){companyScope(actor);for(const permission of ['commerce.read','commerce.sales'] as const){const kind=permission==='commerce.sales'?'sales_rd_pricing_scope_sales':'sales_rd_pricing_scope_read';const current=(await nativeSalesReadRows<{allowed:boolean}>(kind,[actor.assignmentId,actor.userId,actor.role,actor.companyId]))[0]??null;if(!hasPermission(actor,permission)||!current?.allowed)throw new ApiError(403,'SALES_PRICING_ACCESS_CHANGED','The original Company pricing assignment is no longer current.');}}
/** Purchase controls for the retained pricing read. */
export async function salesPricingPurchaseControls(database:SqlDatabase,actor:WorkContext):Promise<Controls|undefined>{const mode=await commercePackageEnforcementMode();if(mode==='disabled')return undefined;await authority(database,actor);const value=(await readPurchasedAccesses(database,mode,actor.companyId,['sales.orders']))['sales.orders'];if(mode==='enforced'&&!value.history)throw new ApiError(403,'PACKAGE_REQUIRED','Sales retained pricing history is required.');return {newWork:value.newWork,settleExisting:value.settleExisting,history:value.history,revision:value.revision};}
