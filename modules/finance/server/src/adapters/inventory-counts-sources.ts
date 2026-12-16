import {nativeFinanceReadAll} from './native-finance-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';import {nativeFinanceGuard,nativeFinanceReadFirst} from './native-finance-read';import type {CountRow} from '@erpx/inventory-server/public/count-contract';
export function inventoryCountSources(db:SqlDatabase){return {async functionalCurrency(companyId:string){return nativeFinanceReadFirst<{currency:string}>('finance_rd_count_functional_currency',[companyId],db);},
async variancePostingConfig(companyId:string){return nativeFinanceReadFirst<CountRow>('finance_rd_count_variance_config',[companyId],db);},
async postingPeriods(companyId:string,count_date:string | number | null,count_date2:string | number | null){return nativeFinanceReadAll<CountRow>('finance_rd_open_period_ids',[companyId,count_date,count_date2],db);},
guardOpenPeriod(key:string,value:"open-period",id:string | number | null){return nativeFinanceGuard('finance_guard_count_open_period',key,value,[id]);}};}
