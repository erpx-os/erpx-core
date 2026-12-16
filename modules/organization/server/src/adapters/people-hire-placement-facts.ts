import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgGuard} from './native-organization-owner-write';
export function peopleHirePlacementFacts(database: SqlDatabase) { return { guard13(key: string, value: "hire-placement", branch_id: string, companyId: string, department_id: string | null, department_id2: string | null, companyId2: string, branch_id2: string) { return nativeOrgGuard('people_hire_placement_guard', key, value, [branch_id, companyId, department_id, department_id2, companyId2, branch_id2], database, companyId); } }; }
