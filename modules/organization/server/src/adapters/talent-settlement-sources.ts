import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgLockStatement} from './native-organization-lock';
export function talentSettlementPlacementReadLocks(database:SqlDatabase){return [nativeOrgLockStatement(database,'org_lock_talent_settlement_placements')];}
