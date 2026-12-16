import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {requireAttachmentDescriptor} from './native-lane-36/client';
import type {TargetRow} from "@erpx/files-server/public/contracts/attachments-operational";
/** Retained operational fact source. Version guard and step remain unsupported
 * for this owner: the former unreachable SQL string has been removed and the
 * target set stays empty, so another retained fact source keeps ownership. */
export function OperationalAttachmentMaintenanceFacts(db:SqlDatabase){void db;return {
 readModuleScoped:(facts:{targetType:string;targetId:string;companyId:string;}):Promise<TargetRow | null>=>{
  if (facts.targetType !== 'maintenance_work') return Promise.resolve(null);
  return requireAttachmentDescriptor(facts.targetType,facts.targetId,facts.companyId) as Promise<TargetRow | null>;
 },versionGuard:(...args:[string,string,string,string,number,number]):SqlStatement | null=>{void args;return null;},versionStep:(...args:[string,string,number,number]):SqlStatement | null=>{void args;return null;}
 };}
