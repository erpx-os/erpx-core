import "server-only";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeSystemNotificationStatement } from './native-system-notification';
import { nativeOwnerReadAll } from './native-owner-read';
/** Owner-planned read: no SQL text from the caller, executed on its own unit. */
const ownerRead = (db: SqlDatabase, company: string, kind: string, values: unknown[]): Promise<SqlStatement> =>
    nativeSystemNotificationStatement(db, company,
        { userId: '', recordType: '', recordId: '', recordVersion: 0, message: '', kind, values_json: JSON.stringify(values) }, '', 0);
export function HandoverCollaborationFacts(database: SqlDatabase) {
    return { readHandoverViewVersions(companyId: string, ids: string[]) {
            return nativeOwnerReadAll<{
                id: string;
                version: number;
            }>(database, companyId, 'operations_handover_view_versions', [companyId, ...ids]);
        },
        async readHandoverAcknowledgementRecipients(postId: string, author_id: string) {
            return (await ownerRead(database, 'system', 'social_handover_recipients', [postId, author_id])).all<{
                user_id: string;
            }>();
        },
        async readHandoverAcknowledgementAcknowledgements(postId: string, version: number, ids: string[]) {
            return (await ownerRead(database, 'system', 'social_handover_acknowledgements', [postId, version, ...ids])).all<{
                user_id: string;
            }>();
        } };
}
