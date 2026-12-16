import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { taskSocialOrigin as nativeTaskOrigin, type Lane16Actor } from './native-lane-16/client';

export function taskSocialOrigin(db: SqlDatabase, taskId: string, actor?: Lane16Actor) {
  return nativeTaskOrigin(db, taskId, actor);
}
