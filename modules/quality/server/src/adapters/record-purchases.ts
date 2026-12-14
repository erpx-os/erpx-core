import "server-only";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {nativeQualityReadSql} from "./native-quality-read";
export async function qualitySourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"staff"|"inbox"|"records"){
 const mode=await commercePackageEnforcementMode();
 if(mode!=="enforced"){if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"supply.quality"});return {where:"TRUE",args:[] as unknown[]};}
 const relevant=surface==="records"?(await nativeQualityReadSql("quality_rd_record_source_relevant_records",[])).sql:surface==="staff"?(await nativeQualityReadSql("quality_rd_record_source_relevant_staff",[])).sql:(await nativeQualityReadSql("quality_rd_record_source_relevant_inbox",[])).sql;
 if(actor.departmentId||!hasPermission(actor,"quality.read"))return {where:`NOT (${relevant})`,args:[]};
 const visibleKind=surface==="staff"?"quality_rd_record_source_visible_staff":surface==="inbox"?"quality_rd_record_source_visible_inbox":"quality_rd_record_source_visible_records";
 const visible=await nativeQualityReadSql(visibleKind,[actor.branchId,actor.branchId,actor.assignmentId,actor.userId,actor.role]);
 return {where:`(NOT (${relevant}) OR ${visible.sql})`,args:[...visible.values]};
}

