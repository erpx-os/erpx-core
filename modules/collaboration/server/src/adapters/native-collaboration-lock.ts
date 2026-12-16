import 'server-only';
import { nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeOwnerReadPlan } from './native-owner-read';

/** Fixed caller-unit lock kinds shared with the Rust Collaboration registry in
 * notification_statement.rs. */
export const COLLABORATION_LOCK_WORK_SOCIAL_SETTLEMENT = 'collaboration_lock_work_social_settlement';
export const COLLABORATION_LOCK_WORK_SOCIAL_SOURCES = 'collaboration_lock_work_social_sources';
export const COLLABORATION_LOCK_MESSAGING_SOURCES = 'collaboration_lock_messaging_sources';
export const COLLABORATION_LOCK_SOCIAL_ATTACHMENT_SOURCES = 'collaboration_lock_social_attachment_sources';
export const COLLABORATION_LOCK_MESSAGING_ATTACHMENT_AUDIENCE = 'collaboration_lock_messaging_attachment_audience';
export const COLLABORATION_LOCK_WORK_PACKAGE_OBLIGATIONS = 'collaboration_lock_work_package_obligations';
export const COLLABORATION_LOCK_SOCIAL_QUOTA = 'collaboration_lock_social_quota';
export const COLLABORATION_LOCK_WORK_TASK_SOCIAL_SOURCES = 'collaboration_lock_work_task_social_sources';
export const COLLABORATION_LOCK_WORK_TASK_SOCIAL_AUDIENCE = 'collaboration_lock_work_task_social_audience';

/** Plan one fixed lock in Rust and prepare it for the caller's open unit. The
 * caller batches the returned statement, preserving the original lock order. */
export async function nativeCollaborationLock(
  db: SqlDatabase,
  companyId: string,
  kind: string,
  values: readonly unknown[] = [],
): Promise<SqlStatement> {
  if (!/^collaboration_lock_[a-z0-9_]{1,100}$/.test(kind))
    throw new ApiError(422, 'COLLABORATION_LOCK_KIND_INVALID', 'Review the Collaboration lock request.');
  return nativeStatement(db, await nativeOwnerReadPlan(companyId, kind, values));
}
