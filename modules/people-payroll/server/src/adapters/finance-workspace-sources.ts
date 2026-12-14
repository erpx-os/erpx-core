import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { readFinanceWorkspacePeoplePayments, type Lane7Actor } from './native-lane-7/client';

/**
 * Native lane-7 replacement of the retired people-payments read. The owner
 * axum service executes the aggregation and projects the rows; this adapter is
 * transport only and fails closed when the native service is unavailable.
 * No TypeScript SQL fallback remains for this read.
 */
export async function financeWorkspacePeoplePayments(_write: SqlDatabase, companyId: string, actor?: Lane7Actor) {
  return readFinanceWorkspacePeoplePayments(companyId, actor);
}
