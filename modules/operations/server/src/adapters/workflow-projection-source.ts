import type {ProjectionSource} from '@erpx/workflow-server/public/job-projector-contract';
import {nativeTaskProjectionSource} from './native-task-projection-source/client';
/** Owner-native read: the Operations owner executes the staff-task projection
 *  statement on its Holding pool and returns the typed row. This module carries
 *  no SQL for this read and has no TypeScript fallback. */
export function taskProjectionSource(holdingId:string,id:string):Promise<ProjectionSource|null>{
  return nativeTaskProjectionSource(holdingId,id);
}
