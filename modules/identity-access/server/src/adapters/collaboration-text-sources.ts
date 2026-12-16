import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';
export function collaborationTextSources(db: SqlDatabase) { return { async activeMentionAccounts(companyId: string, now: number, now2: number) { return executeNativeAll<{
        user_id: string;
    }>(db, await planIdentityControlRead('pc_collab_text_mention_accounts', [companyId, now, now2])); } }; }
