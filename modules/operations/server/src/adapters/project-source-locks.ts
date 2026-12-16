import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOperationsLock,OPERATIONS_LOCK_PROJECT_TASK_SOURCE} from './native-operations-plan';
/** Project structure can inspect/link original Tasks. Match the existing Task
 * owner order: acquire its writer source before a Project writer source, never
 * after a Company advisory lock or an already established data snapshot. */
export function projectTaskSourceReadLocks(database:SqlDatabase){
 return nativeOperationsLock(OPERATIONS_LOCK_PROJECT_TASK_SOURCE,database);
}
