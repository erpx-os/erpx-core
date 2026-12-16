import 'server-only';
import type {SqlDatabase}from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgOne,nativeOrgGuard} from './native-organization-owner-write';

export async function organizationGuard(db: SqlDatabase, companyId: string, key: string) {
  const args = Array(5).fill(companyId) as string[];
  const row = await nativeOrgOne<{snapshot:string}>(db, companyId, 'org_read_organization_graph', args);
  return nativeOrgGuard('org_guard_organization_graph', key, 'organization-snapshot', [...args, row!.snapshot], db, companyId);
}
