import { nativePrepare } from '@erpx/identity-access-server/public/native-identity-write';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { runtimeEnv } from "../../../../../platform/runtime/server/src/public/runtime";
import { planIdentityAssertion, planIdentityStatement } from './native-control-read-plan';
export function peopleDirectoryIdentityFacts(database: SqlDatabase) {
    return { async readSaveDirectoryPersonAccount(linkedMemberUserId: string) {
            const env = await runtimeEnv();
            return planIdentityStatement(env.CONTROL_DB, 'pc_directory_user_email', [linkedMemberUserId])
                .first<{
                id: string;
                email: string;
            }>();
        },
        guard7(commandId: string, value: "member-link", id: string, companyId: string, now: number, now2: number, id2: string, companyId2: string, id3: string) {
            return planIdentityAssertion(database, commandId, value, 'pc_people_directory_member_link_guard', [id, companyId, now, now2, id2, companyId2, id3]);
        },
        stageSetDirectoryStatusEffect4(now: number, user_id: string | number, companyId: string) {
            return nativePrepare("w_2e5c080fd56b")
                .bind(now, user_id, companyId);
        },
        async readPersonAccessAccount(user_id: string | number) {
            const env = await runtimeEnv();
            return planIdentityStatement(env.CONTROL_DB, 'pc_directory_user_id_name_email', [user_id])
                .first();
        },
        readPersonAccessAssignments(user_id: string | number, companyId: string) {
            return planIdentityStatement(database, 'pc_directory_person_assignments', [user_id, companyId])
                .all<Record<string, string | number | null>>();
        } };
}
