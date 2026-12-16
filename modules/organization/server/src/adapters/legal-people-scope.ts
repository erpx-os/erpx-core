import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgOne} from './native-organization-owner-write';
export async function legalPeopleActiveUnit(db: SqlDatabase, companyId: string, id: string, kind: string) { return !!(await nativeOrgOne(db, companyId, 'org_read_node_active_scope', [id, companyId, kind])); }
export async function legalPeopleDepartmentInBranch(db: SqlDatabase, companyId: string, department: string, branch: string) { return !!(await nativeOrgOne(db, companyId, 'org_read_node_active_branch', [department, companyId, branch])); }
