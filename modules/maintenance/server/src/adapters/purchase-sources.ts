import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {maintenanceLockEffect} from "./finance-record-sources";
export function maintenancePurchaseSourceReadLocks(database:SqlDatabase){return [maintenanceLockEffect(database,"maintenance_lk_purchase_sources",[])];}
