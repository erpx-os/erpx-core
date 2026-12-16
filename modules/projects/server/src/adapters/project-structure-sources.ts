import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativeProjectHandoffProject,
  nativeProjectHandoffWork,
  type NativeHandoffWorkRow,
  type ProjectActualsActor,
} from './native-lane-27/client';

/**
 * Projects-owned handoff reads are executed by the lane 27 native axum + sqlx
 * owner. The retained repository methods carry only bounded identities; there
 * is no TypeScript handoff SQL and no fallback reader.
 */
export function projectStructureSources(db: SqlDatabase, caller: ProjectActualsActor) {
    void db; // retained repository signature; no SQL is issued here
    return {
        async handoffProject(id: string, companyId: string) {
            return nativeProjectHandoffProject({ ...caller, companyId }, id);
        },
        async handoffWork(companyId: string, userId: string, _userId2: string, _userId3: string, _userId4: string): Promise<{ results: NativeHandoffWorkRow[] }> {
            return { results: await nativeProjectHandoffWork({ ...caller, companyId, userId }) };
        },
    };
}
