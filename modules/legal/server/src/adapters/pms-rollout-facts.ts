import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeLegalReadFirst} from './native-legal-read';
export function pmsRolloutLegalFacts(db: SqlDatabase) {
    return {
        legal: (companyId: string) => nativeLegalReadFirst('legal_rd_settings_enabled_flag',[companyId],db)
    };
}
