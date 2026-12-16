import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
export function pmsRecordDetailFacts(db: SqlDatabase) {
    return {
        controlRows: (facts: {
            propertyId: string;
            account: string;
            offset: number;
        }) => nativeFinanceReadAll<Record<string,unknown>>('finance_rd_pms_record_control_rows',[facts.propertyId, facts.account, facts.offset],db),
        controlBalance: (facts: {
            propertyId: string;
            account: string;
        }) => nativeFinanceReadFirst<{
            balance: number;
        }>('finance_rd_pms_record_control_balance',[facts.propertyId, facts.account],db)
    };
}
