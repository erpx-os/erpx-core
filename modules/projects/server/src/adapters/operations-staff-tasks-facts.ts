import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeProjectGuard} from './native-projects-read';
export function StaffTasksProjectsFacts(database: SqlDatabase) {
    return { guard13(key: string, value: "task-project", projectId: string, companyId: string, userId: string, userId2: string) {
            return nativeProjectGuard('projects_guard_member_scope', key, value, [projectId, companyId, userId, userId2], database, companyId);
        } };
}
