import { nativeMarketingStatement } from '@erpx/marketing-ui/public/native/native-marketing-command';
import 'server-only';

import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {Row} from '@erpx/commerce-server/public/commerce';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {hasModuleAccess} from '@erpx/platform-catalogue/module-access';
import {ApiError} from "@erpx/platform-runtime-server/public/http";

import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {marketingExpenseSources} from "@erpx/finance-server/public/marketing-expenses";
import {createMarketingCampaignApplication} from "@erpx/marketing-server/application/campaigns";
import {requireMarketingPurchasedRead,marketingFinanceHistory} from "@erpx/marketing-server/adapters/purchases";
function access(a:WorkContext,write=false){requirePermission(a,write?'records.write':'records.read');if(!hasModuleAccess(a.modules,'marketing'))throw new ApiError(403,'MODULE_FORBIDDEN','Marketing access required.');}
function application(a:WorkContext,provided?:SqlDatabase){let resource:Promise<SqlDatabase>|null=provided?Promise.resolve(provided):null;const database=()=>resource??=holdingResources(a.holdingId).then(x=>x.write);return createMarketingCampaignApplication({authorize:write=>access(a,write),authorizeFinance:()=>{requirePermission(a,'finance.read');},
async campaigns(){return (await nativeMarketingStatement('marketing_campaigns_read',{actor:a}).bind(a.companyId).all<Row>()).results;},
costSources:async()=>marketingExpenseSources(await database(),a.companyId),
});}
export async function marketingCampaigns(a:WorkContext){const db=(await holdingResources(a.holdingId)).write;await requireMarketingPurchasedRead(db,a);return application(a,db).campaigns();}
export async function marketingCostSources(a:WorkContext){const db=(await holdingResources(a.holdingId)).write;await requireMarketingPurchasedRead(db,a);return await marketingFinanceHistory(db,a)?application(a,db).costSources():[];}
