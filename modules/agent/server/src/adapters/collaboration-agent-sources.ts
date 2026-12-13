import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeAgentGuard, nativeAgentReadFirst } from './native-agent-read';
import { homeAiName } from './collaboration-home-sources';
export function collaborationAgentSources(db: SqlDatabase) {
    return {
        async quotaAllowed(companyId: string, month: string, companyId2: string, month2: string, companyId3: string, month3: string, companyId4: string, companyId5: string, now: number, userId: string, value: number, maxConcurrent: number, maxPerMinute: number) {
            return nativeAgentReadFirst<{ allowed: number }>('ag_rd_collaboration_agent_quota', [companyId, month, companyId2, month2, companyId3, month3, companyId4, companyId5, now, userId, value, maxConcurrent, maxPerMinute], db);
        },
        guardQuota(usageId: string, value: "quota", companyId: string, value2: string, companyId2: string, value3: string, companyId3: string, value4: string, companyId4: string, companyId5: string, now: number, userId: string, value5: number, maxConcurrent: number, maxPerMinute: number) {
            return nativeAgentGuard('ag_guard_collaboration_agent_quota', usageId, value, [companyId, value2, companyId2, value3, companyId3, value4, companyId4, companyId5, now, userId, value5, maxConcurrent, maxPerMinute], db, companyId);
        },
        async assistantName(companyId: string) {
            return homeAiName(db, companyId);
        },
    };
}
