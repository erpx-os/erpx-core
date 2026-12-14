import 'server-only';
import {nativePlannedLock} from './native-workflow-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
export async function lockWorkApprovalSettlementSources(database:SqlDatabase){return (await nativePlannedLock(database,'wf_native_lock_work_settlement_sources')).run();}

/** Task commands may write approval steps, so acquire writer leases directly. */
export async function workTaskApprovalSourceLocks(database:SqlDatabase){return nativePlannedLock(database,'wf_native_lock_work_task_sources');}
