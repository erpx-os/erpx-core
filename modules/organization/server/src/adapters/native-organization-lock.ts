import 'server-only';
import lockPlans from './organization-lock-plans.json' with { type: 'json' };
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

/** Synchronous owner-contract lock statement for callers that must return one
 * statement or batch synchronously. The statement text is the Rust-bound JSON
 * contract; the platform helper prepares it on the caller's open unit. */
const locks = lockPlans as Readonly<Record<string, string>>;

export function nativeOrgLockStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[] = [],
): SqlStatement {
  if (!/^org_lock_[a-z0-9_]{1,100}$/.test(kind) || !Object.hasOwn(locks, kind))
    throw new ApiError(503, 'NATIVE_ORGANIZATION_LOCK_PLAN_UNAVAILABLE', 'The native Organization lock plan is unavailable.');
  const sql = locks[kind]!;
  if ((sql.match(/\?/g) ?? []).length !== values.length)
    throw new ApiError(503, 'NATIVE_ORGANIZATION_LOCK_PLAN_UNAVAILABLE', 'The native Organization lock plan is unavailable.');
  return nativeStatement(db, { sql, values: [...values] });
}
