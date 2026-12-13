import "server-only";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {commercePackageEnforcementMode,readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {requireQualityPurchasedRead} from "@erpx/quality-server/adapters/purchases";
import {nativeQualityReadFirst,nativeQualityReadSql} from "./native-quality-read";
export async function qualitySourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"staff"|"inbox"|"records"){
 const mode=await commercePackageEnforcementMode();
 if(mode!=="enforced"){if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"supply.quality"});return {where:"TRUE",args:[] as unknown[]};}
 const type=surface==="staff"?"staff_notifications.record_type":"e.source_type";
 const relevant=surface==="records"?(await nativeQualityReadSql("quality_rd_record_source_relevant_records",[])).sql:`${type} IN ('quality_hold','inventory_quality_hold','quality_alert','inventory_quality_alert','inventory_quality_spec')`;
 if(actor.departmentId||!hasPermission(actor,"quality.read"))return {where:`NOT (${relevant})`,args:[]};
 const visibleKind=surface==="staff"?"quality_rd_record_source_visible_staff":surface==="inbox"?"quality_rd_record_source_visible_inbox":"quality_rd_record_source_visible_records";
 const visible=await nativeQualityReadSql(visibleKind,[actor.branchId,actor.branchId,actor.assignmentId,actor.userId,actor.role]);
 return {where:`(NOT (${relevant}) OR ${visible.sql})`,args:[...visible.values]};
}
export async function requireQualityWorkspaceRecordRead(database:SqlDatabase,actor:WorkContext,_moduleId:string,id:string){
 if(await commercePackageEnforcementMode()==="disabled")return;
 // These three probes are committed reads: the owner executes them on the
 // registered Holding pool and returns the rows, so no SQL crosses back here.
 const holding={holdingId:actor.holdingId,holdingSlug:actor.holdingSlug};
 const holdId=(await nativeQualityReadFirst<{hold_id:string}>("quality_rd_alert_hold_id",[id],holding))?.hold_id;
 if(holdId){await requireQualityPurchasedRead(database,actor,holdId);return;}
 if(await nativeQualityReadFirst("quality_rd_hold_exists",[id],holding)){await requireQualityPurchasedRead(database,actor,id);return;}
 if(await nativeQualityReadFirst("quality_rd_spec_exists",[id],holding))await requireQualityPurchasedRead(database,actor);
}
