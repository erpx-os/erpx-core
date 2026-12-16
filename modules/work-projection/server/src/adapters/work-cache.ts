import { nativeWorkFirst, WP_RD_WORK_CACHE_FENCE } from "./native-work-plan";
import type {WorkSnapshot} from "@erpx/work-projection-server/domain/work-items";
import "server-only";
import { createHash } from "node:crypto";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

import { cacheGet, cacheSet, redisCacheEnabled } from "@erpx/platform-runtime-server/public/runtime/redis-cache";

import type {CacheFence,InFlight,CachedResult} from "@erpx/work-projection-server/domain/work-cache";
import {createWorkCache,type WorkCacheUnit} from "../application/work-cache";
const shared = globalThis as typeof globalThis & {
  erpxWorkFillsV2?: Map<string, InFlight>; erpxWorkResultsV1?: Map<string, CachedResult>;
};
const pending = shared.erpxWorkFillsV2 ??= new Map<string, InFlight>();
const results = shared.erpxWorkResultsV1 ??= new Map<string, CachedResult>();

const service=createWorkCache({clock:{now:()=>Date.now()},pending,results,bytes:value=>Buffer.byteLength(value),hash:value=>createHash("sha256").update(value).digest("hex"),configuration:()=>({environment:process.env.ERPX_ENVIRONMENT??"local",databaseManifest:process.env.ERPX_DATABASE_MANIFEST,deploymentId:process.env.NEXT_DEPLOYMENT_ID??"standalone-dev"}),redisEnabled:redisCacheEnabled,get:cacheGet,set:cacheSet,report:(status,reason)=>{if(process.env.ERPX_PERF_LOG==="1")console.info(JSON.stringify({event:"work_cache",status,reason}));}});
export function workCacheUnit(db:SqlDatabase):WorkCacheUnit{return {readFence:()=>nativeWorkFirst<{database:string;revision:string;covered:boolean;deadline:number|null}>(WP_RD_WORK_CACHE_FENCE,[],db)};}
export function workCacheKey(actor: WorkContext,fence: CacheFence){return service.workCacheKey(actor,fence);}
export function workCacheFence(db: SqlDatabase){return service.workCacheFence(workCacheUnit(db));}
export function cachedWorkSnapshot(actor: WorkContext,db: SqlDatabase,load: () => Promise<WorkSnapshot>){return service.cachedWorkSnapshot(actor,workCacheUnit(db),load);}
