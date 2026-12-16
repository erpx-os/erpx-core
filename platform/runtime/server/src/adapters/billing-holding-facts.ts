import type {PoolClient,Pool} from 'pg';
import { planRuntimeControlPlane } from './native-runtime-control-plane';
export function billingHoldingFacts(db:Pick<PoolClient|Pool,'query'>){return {
 holdingExists:async(id:string)=>{const plan=await planRuntimeControlPlane('runtime_rd_holding_exists',[id]);return db.query(plan.sql,[...plan.values]);},
 holdingSlug:async(id:string)=>{const plan=await planRuntimeControlPlane('runtime_rd_holding_slug_by_id',[id]);return db.query<{slug:string}>(plan.sql,[...plan.values]);},
}}
