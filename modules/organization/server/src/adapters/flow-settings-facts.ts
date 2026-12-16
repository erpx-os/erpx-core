import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgAll} from './native-organization-owner-write';

export function departmentFlowSettingsHistory(db: SqlDatabase, companyId: string, departmentIds: string[]) {
  return nativeOrgAll<{
      department_id: string; version: number; published_by: string; reason: string; created_at: number;
    }>(db, companyId, 'org_read_department_flow_history', [companyId, JSON.stringify(departmentIds)]);
}
