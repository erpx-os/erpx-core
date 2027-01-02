import 'server-only';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { nativeSystemNotificationStatement } from './native-system-notification';

/** Native-owned Workflow next-action notice statement. The fixed document table
 * and recipient expression come from the native Workflow planning composition. */
export function stageWorkflowNotification(
  db: SqlDatabase,
  actor: WorkContext,
  input: {
    id: string;
    kind: string;
    now: number;
    companyId: string;
    recordId: string;
    actorId: string;
    documentTable: string;
    recipientSql: string;
  },
): Promise<SqlStatement> {
  void actor;
  void input.recipientSql;
  return nativeSystemNotificationStatement(
    db,
    input.companyId,
    {
      userId: input.actorId,
      recordType: input.kind,
      recordId: input.recordId,
      recordVersion: 1,
      message: '',
      kind: 'workflow_notification',
      documentTable: input.documentTable,
      recipientSql: 'workflow_recipient_primary',
    },
    input.id,
    input.now,
  );
}
