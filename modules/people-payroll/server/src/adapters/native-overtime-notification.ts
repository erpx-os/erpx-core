import 'server-only';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { nativeSystemNotificationStatement } from '@erpx/collaboration-server/public/native/native-system-notification';

/** Native-owned Overtime approval notification statement. */
export async function nativeOvertimeNotification(
  db: SqlDatabase,
  actor: WorkContext,
  scope: { company_id: string },
  userId: string,
  type: string,
  id: string,
  version: number,
  message: string,
): Promise<SqlStatement> {
  return nativeSystemNotificationStatement(
    db,
    scope.company_id,
    {
      userId,
      recordType: type,
      recordId: id,
      recordVersion: version,
      message,
    },
    `overtime-${id}-${version}`,
    Date.now(),
  );
}
