import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeQualityLock} from './native-quality-read';
import {QUALITY_LOCK_SALES_SETTLEMENT} from './native-quality-lock';
export async function salesQualitySettlementSourceReadLocks(database:SqlDatabase){return nativeQualityLock(QUALITY_LOCK_SALES_SETTLEMENT,database);}
