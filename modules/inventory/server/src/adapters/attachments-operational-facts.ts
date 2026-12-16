import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {TargetRow} from "@erpx/files-server/public/contracts/attachments-operational";
import {nativeInventoryReadFirst} from './native-inventory-read';
export function OperationalAttachmentInventoryFacts(db:SqlDatabase){return {
/** Owner-native read: planned by `RD_ATTACHMENT_OPERATIONAL_TRANSFER` and
 * executed on the caller's unit; this module carries no SQL for it. */
readInventoryTransfers1:(facts:{targetId:string;companyId:string;})=>nativeInventoryReadFirst<TargetRow & {
        source_branch_id: string;
        target_branch_id: string;
        status: string;
        created_by: string;
        prepared_by: string;
        delivery_mode: string;
      }>('inventory_rd_attachment_operational_transfer',[facts.targetId,facts.companyId],db),
/** Census: the operational owner set is empty (no allowed targets), so the
 * retired guard/step returned null for every target type and were
 * unreachable. The null fallthrough is the contract; no statement is
 * composed for the empty owner set. */
versionGuard:(_commandId:string,_targetType:string,_targetId:string,_companyId:string,_version:number,_index:number)=>null,
versionStep:(_targetType:string,_targetId:string,_expectedVersion:number,_now:number)=>null
};}
