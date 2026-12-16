import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {Row} from '@erpx/commerce-server/public/commerce';
import {nativeFinanceReadAll} from './native-finance-read';
export function productionCommandSources(db:SqlDatabase){return {async accounts(companyId:string,companyId2:string){return nativeFinanceReadAll<Row>('finance_rd_production_command_accounts',[companyId,companyId2],db);}};}
