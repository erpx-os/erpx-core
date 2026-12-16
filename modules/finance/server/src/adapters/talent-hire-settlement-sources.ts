import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeFinanceLockEffect} from './native-finance-lock';
export function talentHireSettlementMoneyReadLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_money_snapshots_share',[],database)];}
