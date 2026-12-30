import type {Row} from '@erpx/commerce-server/public/commerce';
import type {MarketingCostSource} from "@erpx/marketing-server/domain/campaigns";
export function createMarketingCampaignApplication(ports:{authorize(write?:boolean):void;authorizeFinance():void;campaigns():Promise<Row[]>;costSources():Promise<MarketingCostSource[]>}){
 return {
  async campaigns(){ports.authorize();return ports.campaigns();},
  async costSources(){ports.authorize();ports.authorizeFinance();return ports.costSources();},
 };
}
