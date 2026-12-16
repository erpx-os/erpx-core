import "server-only";
import {nativeFinanceReadFirst} from './native-finance-read';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
export function pmsRolloutFinanceFacts(db: SqlDatabase) {
    return {
        finance: (companyId: string) => nativeFinanceReadFirst('finance_rd_pms_rollout_finance_ready', [companyId], db)
    };
}
