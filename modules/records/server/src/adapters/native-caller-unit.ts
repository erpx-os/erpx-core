import "server-only";
import contract from "./records-caller-unit-plans.json" with {type:"json"};
import {nativeStatement} from "@erpx/platform-runtime-server/public/native-plan";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";

/** Closed owner kinds shared with the Rust `caller_unit_plans` registry. The
 * statement text is the Rust-bound JSON contract; this port only validates the
 * kind and its exact bind count, then prepares it on the caller's open unit so
 * the caller's unit still owns the guard, CAS step or source lock. */
export const RECORDS_PLAN_ATTACHMENT_VERSION_STEP = "attachmentVersionStep";
export const RECORDS_PLAN_COMMERCE_OWNER_SOURCE_LOCK = "commerceOwnerSourceLock";
export const RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK = "legalRequestSourceLock";
export const RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK = "legalApprovalSourceLock";
type RecordsCallerUnitKind=typeof RECORDS_PLAN_ATTACHMENT_VERSION_STEP|typeof RECORDS_PLAN_COMMERCE_OWNER_SOURCE_LOCK|typeof RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK|typeof RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK;
const plans:Readonly<Record<RecordsCallerUnitKind,string>> = contract;
const arity:Readonly<Record<RecordsCallerUnitKind,number>> = {[RECORDS_PLAN_ATTACHMENT_VERSION_STEP]:3,[RECORDS_PLAN_COMMERCE_OWNER_SOURCE_LOCK]:0,[RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK]:0,[RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK]:0};
const invalid=():never=>{throw new Error("RECORDS_CALLER_UNIT_PLAN_INVALID");};
function recordsCallerUnitPlan(kind:RecordsCallerUnitKind,values:readonly unknown[]=[]):Readonly<{sql:string;values:readonly unknown[]}>{
 const sql=plans[kind];if(!sql)return invalid();
 if((sql.split("?").length-1)!==arity[kind]||values.length!==arity[kind])return invalid();
 return {sql,values:[...values]};
}
export function recordsCallerUnitStatement(database:SqlDatabase,kind:RecordsCallerUnitKind,values:readonly unknown[]=[]):SqlStatement{
 return nativeStatement(database,recordsCallerUnitPlan(kind,values));
}
