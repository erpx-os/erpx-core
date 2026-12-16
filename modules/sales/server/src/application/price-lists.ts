import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import type {PriceListRow} from '@erpx/sales-server/domain/price-lists';
/** Retained price-list workspace read. Create/update/decide (the draft and
 * activation lifecycle) are native-owned; no TS mutation mirror remains. */
export interface PriceListRepository {
 workspace():Promise<{lists:PriceListRow[];items:PriceListRow[];products:PriceListRow[];customers:PriceListRow[];settings:PriceListRow|null}>;
}
export function createPriceListApplication(ports:{authorize():void;companyScope:boolean;canApprove:boolean;repository():Promise<PriceListRepository>}){
 function authorize(){ports.authorize();if(!ports.companyScope)throw new BusinessRuleError(403,'COMPANY_PRICING_SCOPE_REQUIRED','Use a Company sales assignment to manage price lists.');}
 return {
  async workspace(){authorize();const facts=await (await ports.repository()).workspace();return {lists:facts.lists,items:facts.items,products:facts.products,customers:facts.customers,currency:String(facts.settings?.currency??''),canApprove:ports.canApprove};},
 };
}
