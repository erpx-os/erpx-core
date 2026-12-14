import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {followupProjectionScope} from "@erpx/sales-server/adapters/followup-purchases";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {nativeSalesReadRows} from './native-sales-read';
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
type Row={id:string;next_action:string;due_date:string;status:string;version:number;branch_id:string;department_id:string|null;owner_id:string;owner_name:string|null};
export function calendarCustomerFollowupsSalesFacts(db: SqlDatabase,actor:WorkContext) { return { read1: async (facts: {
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
    }) => { const purchase=await followupProjectionScope(db,actor,"c"),kind=purchase.args.length?(hasPermission(actor,'commerce.read')?'sales_rd_calendar_followups_purchase_read':'sales_rd_calendar_followups_purchase_deny'):'sales_rd_calendar_followups_true',binds=[facts.value1, facts.value2, facts.value2, facts.value3, facts.value3, facts.value4, facts.value5, facts.value6, facts.value7, facts.value8, facts.value8, facts.value9, facts.value9, facts.value10, facts.value10,...purchase.args],rows:Row[]=[];let due='',cursor='';while(rows.length<facts.value11){const size=Math.min(500,facts.value11-rows.length),page=await nativeSalesReadRows<Row>(kind,[...binds,due,due,cursor,size]);rows.push(...page);if(page.length<size)return rows;const last=page[page.length-1]!;due=String(last.due_date);cursor=String(last.id);}return rows; } }; }
