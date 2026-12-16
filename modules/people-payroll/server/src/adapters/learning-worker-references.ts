import 'server-only';
import {nativePpLock} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {PP_LOCK_LEARNING_WORKER_SOURCES} from './pp-lock-tail-r68-native';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';

/** Learning's included learner foundation exposes identity and placement only.
 * Its original reviewer scope applies before rows are returned or selected.
 * Learning owns the current IAM and purchased-capability decision; no People
 * directory, compensation, contact or lifecycle authority is implied. */
const args=(actor:WorkContext)=>[actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId];
export function learningWorkerReferenceSourceReadLocks(database:SqlDatabase){
 return [nativePpLock(PP_LOCK_LEARNING_WORKER_SOURCES,[]).withContext({db:database})];
}

