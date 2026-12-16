import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {planRuntimeControlPlane} from './native-runtime-control-plane';
export function posStripeBindingFacts(db:SqlDatabase){return {slug:async(holdingId:string)=>{const plan=await planRuntimeControlPlane('runtime_rd_holding_slug_by_id',[holdingId]);return db.prepare(plan.sql).bind(...plan.values).first<Record<string,string|number|boolean|null>>();}};}
