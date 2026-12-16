import "server-only";
import { headers } from "next/headers";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import {listTasks} from '@erpx/operations-server/public/staff-tasks';
import {taskWorkState} from '@erpx/operations-server/public/staff-task-read';
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {listExpenses,canEditExpense,canReviewExpense,canPostExpenses} from '@erpx/people-payroll-server/public/expense-read';
import { canReadCounts, canEditCount, canReviewCount, type CountRow } from "@erpx/inventory-server/public/inventory-counts";
import { nativeCountList } from "@erpx/inventory-server/public/native-count-read";
import {countSourceAccess} from "@erpx/inventory-server/public/count-purchases";
import {transferSourceAccess} from "@erpx/inventory-server/public/transfer-purchases";
import { listTransfers, canEditTransfer, canReviewTransfer } from "@erpx/inventory-server/public/inventory-transfer-read";
import { createDomainWork, type DomainWorkPorts } from "@erpx/work-projection-server/application/domain-work";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
function domainWorkPorts(db: SqlDatabase): DomainWorkPorts {
    const countAccess=new WeakMap<WorkContext,Map<string,Awaited<ReturnType<typeof countSourceAccess>>>>();
    const transferAccess=new WeakMap<WorkContext,Awaited<ReturnType<typeof transferSourceAccess>>>();
    return { listTasks: (...args) => listTasks(db, ...args),
        taskWorkState: (...args) => taskWorkState(db, ...args),
        listExpenses,
        canEditExpense,
        canReviewExpense,
        canPostExpenses,
        // Native stock-count reads own the list (Rust variant selection +
        // HTTP binds behind nativeCountList); request headers are taken
        // from the ambient request, mirroring the workplace presenters and
        // the nativeTransferList sibling below (next/headers).
        listCounts:async actor=>{try{const request=new Request(`http://erp.invalid/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/stock-counts`,{headers:await headers()});const rows=(await nativeCountList(request,actor.holdingSlug)).counts as CountRow[],access=new Map<string,Awaited<ReturnType<typeof countSourceAccess>>>();for(const row of rows)access.set(String(row.id),await countSourceAccess(db,actor,String(row.id)));countAccess.set(actor,access);return rows;}catch(error){if(error instanceof ApiError&&[403,404].includes(error.status))return [];throw error;}},
        canReadCounts,
        canEditCount:(actor,row)=>canEditCount(actor,row)&&(countAccess.get(actor)?.get(String(row.id))?.newWork??true),
        canReviewCount:(actor,row)=>canReviewCount(actor,row)&&(countAccess.get(actor)?.get(String(row.id))?.settleExisting??true),
        listTransfers:async actor=>{const access=await transferSourceAccess(db,actor);transferAccess.set(actor,access);return access&&!access.history?[]:listTransfers(actor);},
        canEditTransfer:(actor,row)=>canEditTransfer(actor,row)&&(transferAccess.get(actor)?.newWork??true),
        canReviewTransfer:(actor,row)=>canReviewTransfer(actor,row)&&(transferAccess.get(actor)?.settleExisting??true) };
}
export async function getDomainWork(actor: WorkContext, source?: "expense" | "stock_count" | "transfer" | "staff_task") { const { write } = await holdingResources(actor.holdingId); return createDomainWork(domainWorkPorts(write)).getDomainWork(actor, source); }
export async function getStaffWork(actor: WorkContext) { const { write } = await holdingResources(actor.holdingId); return createDomainWork(domainWorkPorts(write)).getStaffWork(actor); }
