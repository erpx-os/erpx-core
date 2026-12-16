import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeCommerceReadFirst} from './native-commerce-read';
export function expensePostingConfiguration(db: SqlDatabase, companyId: string) {
    return nativeCommerceReadFirst<Record<string, string | number | null>>('commerce_rd_settings_by_company', [companyId], db);
}
