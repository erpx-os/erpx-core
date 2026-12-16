import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeManufacturingReadFirst} from "./native-manufacturing-read";
export function policyManufacturingFacts(db:SqlDatabase){return {readDescriptor:(facts:{targetId:string;companyId:string;targetType:string;})=>facts.targetType==="production_run"?nativeManufacturingReadFirst<{ company_id: string; branch_id: string | null; department_id: string | null; version: number; }>("attachment-order-descriptor-aliased",{id:facts.targetId,companyId:facts.companyId},db):Promise.resolve(null)};}
