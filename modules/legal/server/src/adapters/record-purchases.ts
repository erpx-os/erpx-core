import "server-only";
import {hasModuleAccess} from "@erpx/platform-catalogue/module-access";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {legalPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {visibility} from "@erpx/legal-server/adapters/legal/access";
import {legalItemPurchasePredicate,legalReleasePredicate} from "@erpx/legal-server/adapters/purchases";
import contract from './legal-record-sources.json' with {type:'json'};
const fill = (template: string, values: Record<string, string>) => {
  let rendered = template;
  for (const [name, value] of Object.entries(values)) {
    const token = `{${name}}`;
    if (!rendered.includes(token)) throw new Error('LEGAL_RECORD_SOURCES_CONTRACT_INVALID');
    rendered = rendered.split(token).join(value);
  }
  return rendered;
};
function nativeSource(actor:WorkContext,id:string,company:string,purchased=true){const scope=visibility(actor,"legal_native");return {where:fill(contract.nativeSource,{id,company,scope:scope.sql,permission:hasModuleAccess(actor.modules,"legal")&&hasPermission(actor,"legal.read")?"TRUE":"FALSE",assignment:assignmentReadSql("legal_native","legal.read"),release:legalReleasePredicate(actor,"legal_native"),purchase:purchased?`AND ${legalItemPurchasePredicate("legal_native")}`:""}),args:[...scope.values,actor.assignmentId,actor.userId,actor.role]};}
/** Only persisted Legal sources are classified. Unrelated generic records keep
 * their original policy; a notification with a missing native source is hidden. */
export async function legalSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"records"|"staff"|"inbox"){
 const mode=await legalPackageEnforcementMode();if(mode!=="enforced"){if(mode==="shadow")await readPurchasedAccesses(database,mode,actor.companyId,["legal.contracts","legal.documents","legal.matters","legal.obligations","legal.access"]);return {where:"TRUE",args:[] as (string|number|null)[]};}
 const id=surface==="records"?"workspace_records.id":surface==="staff"?"staff_notifications.record_id":"e.source_id",company=surface==="records"?"workspace_records.company_id":surface==="staff"?"staff_notifications.company_id":"e.company_id",scope=nativeSource(actor,id,company);
 if(surface==="records")return {where:`(NOT(module_id='legal' AND ${fill(contract.actualSource,{id})}) OR ${scope.where})`,args:scope.args};
 const type=surface==="staff"?"staff_notifications.record_type":"e.source_type";return {where:`(${type}<>'legal' OR ${scope.where})`,args:scope.args};
}
