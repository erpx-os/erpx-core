import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {financeBankCalendarPurchase} from "@erpx/finance-server/adapters/calendar-purchases";
import {financePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {nativeFinanceReadAll} from './native-finance-read';
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
export function calendarSupplierBatchesFinanceFacts(db: SqlDatabase,actor:WorkContext) {
    return { read1: async (facts: {
            value1: string;
            value2: string;
            value3: string;
            value4: "mine" | "team";
            value5: string;
            value6: string | null;
            value7: string;
            value8: number;
        }) => {
            const purchase=await financeBankCalendarPurchase(db,actor,"b"),mode=await financePackageEnforcementMode();
            const kind=mode==="disabled"?'finance_rd_calendar_supplier_batches_disabled':mode==="shadow"?'finance_rd_calendar_supplier_batches_shadow':'finance_rd_calendar_supplier_batches_enforced';
            const args=mode==="disabled"?[facts.value1,facts.value2,facts.value3,facts.value4,facts.value5,facts.value5,facts.value5,facts.value6,facts.value6,facts.value7,facts.value7,facts.value8]:[facts.value1,facts.value2,facts.value3,facts.value4,facts.value5,facts.value5,facts.value5,facts.value6,facts.value6,facts.value7,facts.value7,...purchase.args,facts.value8];
            return (await nativeFinanceReadAll<{id:string;planned_date:string;status:string;version:number;unknown_count:number}>(kind,args,db)).results;
        } };
}
