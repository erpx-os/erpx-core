import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {TargetRow} from "@erpx/files-server/public/contracts/attachments-operational";
import {nativeManufacturingGuard,nativeManufacturingReadFirst} from "./native-manufacturing-read";
import {nativeManufacturingWrite,MANUFACTURING_WRITE_SPECIFICATION_VERSION_STEP} from "./native-manufacturing-plan";
export function OperationalAttachmentManufacturingFacts(db:SqlDatabase){return {
readModuleScoped:(facts:{targetType:string;targetId:string;companyId:string;})=>{const kind=facts.targetType==="production_run"?"attachment-order-descriptor":undefined;if(!kind)throw new TypeError("Unknown operational attachment target.");return nativeManufacturingReadFirst<TargetRow>(kind,{id:facts.targetId,companyId:facts.companyId},db);},
readManufacturingSpecifications1:(facts:{targetId:string;companyId:string;})=>nativeManufacturingReadFirst<TargetRow>("attachment-specification-descriptor",{id:facts.targetId,companyId:facts.companyId},db),versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>targetType==="manufacturing_spec"?nativeManufacturingGuard(db,commandId,`attachment-owner-${index}`,"guard-attachment-specification-version",{id:targetId,companyId,version}):null,versionStep:(targetType:string,targetId:string,expectedVersion:number,now:number)=>targetType==="manufacturing_spec"?nativeManufacturingWrite(MANUFACTURING_WRITE_SPECIFICATION_VERSION_STEP,db,[now,targetId,expectedVersion]):null
};}
