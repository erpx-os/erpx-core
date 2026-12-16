import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeAgentGuard } from './native-agent-read';
export function collaborationAiSources(db: SqlDatabase) {
    return {
        guardQuota(id: string, value: "quota", companyId: string, month: string, companyId2: string, month2: string, companyId3: string, companyId4: string, now: number, userId: string, value2: number, maxConcurrent: number, maxPerMinute: number) {
            return nativeAgentGuard('ag_guard_collaboration_ai_quota', id, value, [companyId, month, companyId2, month2, companyId3, companyId4, now, userId, value2, maxConcurrent, maxPerMinute], db, companyId);
        },
    };
}
