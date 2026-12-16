import { assertion } from '@erpx/workflow-server/public/command-assertions';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

/** Hand one owner-planned guard condition to the unchanged Workflow assertion
 * path. The condition crosses as a value, so no SQL literal lives at a Records
 * call site. */
export function nativeRecordsAssert(
  database: SqlDatabase,
  key: string,
  step: string,
  condition: string,
  values: readonly (string | number | null)[],
) {
  return assertion(database, key, step, condition, [...values]);
}
