import {nativeFinanceReadAll} from './native-finance-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {TransferRow as Row} from '@erpx/inventory-server/public/transfer-contract';

export function inventoryTransitSources(db:SqlDatabase){
  return {
    postingPeriods(companyId:string){
      return nativeFinanceReadAll<Row>('finance_rd_transit_open_periods', [companyId], db);
    },
    lossAccounts(companyId:string,chartId:string | number | null){
      return nativeFinanceReadAll<Row>('finance_rd_transit_loss_accounts', [companyId,chartId], db);
    },
  };
}
