import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeFinanceLockEffect} from './native-finance-lock';
export function assetsSettlementFinancialAssetReadLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_assets_only_share',[],database)];}
