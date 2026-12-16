import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFinanceLockEffect} from './native-finance-lock';
export function performanceCompensationMoneySourceReadLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_performance_compensation_share',[],database)];}
