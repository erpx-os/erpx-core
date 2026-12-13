import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeAgentReadFirst} from './native-agent-read';
import {homeAiName} from './collaboration-home-sources';
export function collaborationTextSources(db: SqlDatabase) {
    return {
        async assistantName(companyId: string) {
            return homeAiName(db, companyId);
        },
        async currentAssistantName(companyId: string) {
            return homeAiName(db, companyId);
        },
        async previousAssistantName(companyId: string, label: string) {
            return nativeAgentReadFirst<Record<string, unknown>>('ag_rd_home_name_history_exists', [companyId, label], db);
        },
    };
}
