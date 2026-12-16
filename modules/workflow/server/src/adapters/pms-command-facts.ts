import "server-only";
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
export function pmsWorkflowFacts(db: SqlDatabase) {
    return {
        deleteCommandAssertions: (facts: {
            id: `${string}-${string}-${string}-${string}-${string}`;
            companyId: string;
        }) => nativeClearCommandAssertions(db, facts.companyId, facts.id).then(s=>s.run())
    };
}
