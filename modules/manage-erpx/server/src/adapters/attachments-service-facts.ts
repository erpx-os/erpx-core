import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeManageOwnerReadFirst} from './native-owner-read';
export function attachmentServiceManageErpxFacts(db: SqlDatabase) { return { readBetaPolicy20: (facts: {
        companyId: string;
    }) => nativeManageOwnerReadFirst<{
        storage_bytes: number;
    }>('manage_rd_beta_policy_point_storage',[facts.companyId],db) }; }
