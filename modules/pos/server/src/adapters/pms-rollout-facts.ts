import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativePosPmsRolloutFactsStatement } from "./native-pos-core-statement";
export function pmsRolloutPosFacts(db: SqlDatabase) {
    return {
        pos: (companyId: string) => nativePosPmsRolloutFactsStatement(db, companyId)
    };
}
