import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeAgentReadFirst} from './native-agent-read';
export function homeAiName(db: SqlDatabase, companyId: string) {
    return nativeAgentReadFirst<{
        home_ai_name: string;
    }>('ag_rd_home_ai_name', [companyId], db);
}
export function collaborationHomeSources(db: SqlDatabase) {
    return { async aiName(companyId: string) {
            return homeAiName(db, companyId);
        } };
}
