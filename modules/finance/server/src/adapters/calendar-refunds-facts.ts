import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {financeBankCalendarPurchase} from "@erpx/finance-server/adapters/calendar-purchases";
import {financePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {nativeFinanceReadAll} from './native-finance-read';
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
export function calendarRefundsFinanceFacts(db: SqlDatabase,actor:WorkContext) {
    return { read1: async (facts: {
            value1: string;
            value2: string | null;
            value3: string | null;
            value4: string;
            value5: string;
            value6: string;
            value7: "mine" | "team";
            value8: string;
            value9: string | null;
            value10: string;
            value11: number;
        }) => {
            const purchase=await financeBankCalendarPurchase(db,actor,"o"),mode=await financePackageEnforcementMode();
            const kind=mode==="disabled"?'finance_rd_calendar_refunds_disabled':mode==="shadow"?'finance_rd_calendar_refunds_shadow':'finance_rd_calendar_refunds_enforced';
            const args=mode==="disabled"?[facts.value1,facts.value2,facts.value2,facts.value3,facts.value3,facts.value4,facts.value5,facts.value6,facts.value7,facts.value8,facts.value8,facts.value8,facts.value9,facts.value9,facts.value10,facts.value10,facts.value11]:[facts.value1,facts.value2,facts.value2,facts.value3,facts.value3,facts.value4,facts.value5,facts.value6,facts.value7,facts.value8,facts.value8,facts.value8,facts.value9,facts.value9,facts.value10,facts.value10,...purchase.args,facts.value11];
            return (await nativeFinanceReadAll<{id:string;obligation_id:string;planned_date:string;status:string;version:number;branch_id:string;department_id:string|null;prepared_by:string;owner_name:string;number:string}>(kind,args,db)).results;
        } };
}
