import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePosLockContract} from './native-pos-lock';
export function posInitialPhysicalStockAccountingLocks(database:SqlDatabase){return nativePosLockContract('pos_lock_initial_physical_stock_accounting',database);}
