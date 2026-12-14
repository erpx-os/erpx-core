import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {maintenanceLockEffect} from "./finance-record-sources";
/** Settlement-ref head template retired to the read-head-sources contract
 * (Rust read_head.rs); this module keeps only the native planned lock. */
export function maintenanceAssetSettlementRefReadLocks(database:SqlDatabase){return [maintenanceLockEffect(database,"maintenance_lk_settlement_refs",[])];}
