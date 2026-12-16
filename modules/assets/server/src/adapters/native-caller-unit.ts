import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeWorkflowWrite} from "@erpx/workflow-server/public/native-workflow-evidence";

/** Closed owner kinds resolved by the Workflow wave3 planner. This port
 * builds synchronous native-write descriptors only; the planner owns the
 * fixed statements and the caller unit executes them at resolution, so the
 * guard, CAS step and lock keep their caller-unit ownership without any
 * statement text in this package. The guard caller passes its binds plus
 * the closed selector last; the lock caller passes the single lock
 * selector because the descriptor requires at least one value. Exact arity
 * is enforced by the planner at resolution. */
export const ASSET_PLAN_ATTACHMENT_VERSION_GUARD = "wf_native_asset_attachment_assertion";
export const ASSET_PLAN_ATTACHMENT_VERSION_STEP = "wf_native_asset_attachment_version_step";
export const ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK = "wf_native_asset_financial_physical_lock";
export const ASSET_FINANCIAL_PHYSICAL_LOCK_TOKEN = "asset-financial-physical";
const ASSET_ATTACHMENT_OWNER_VERSION_TOKEN = "asset-attachment-owner-version";
type AssetCallerUnitKind=typeof ASSET_PLAN_ATTACHMENT_VERSION_GUARD|typeof ASSET_PLAN_ATTACHMENT_VERSION_STEP|typeof ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK;
export function assetCallerUnitStatement(database:SqlDatabase,kind:AssetCallerUnitKind,values:readonly unknown[]=[]){
 return nativeWorkflowWrite(kind,values);
}
export function assetCallerUnitAssertion(database:SqlDatabase,commandId:string,step:string,values:readonly unknown[]=[]){
 return nativeWorkflowWrite(ASSET_PLAN_ATTACHMENT_VERSION_GUARD,[commandId,step,...values,ASSET_ATTACHMENT_OWNER_VERSION_TOKEN]);
}
