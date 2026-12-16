import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { ProjectMilestoneRow } from '@erpx/projects-server/domain/milestones';
import { ownedProjectWbs } from '@erpx/projects-ui/public/native-project-wbs-owned';

/** Native Projects WBS milestones. The mounted owner read performs the
 * Company/membership, purchase, context and serializable-boundary checks; there
 * is no TypeScript query and no TS reader fallback. The retained `db` first
 * parameter keeps the shared Staff API port signature unchanged. */
export async function listProjectMilestones(
    _db: SqlDatabase,
    actor: WorkContext,
    projectId: string,
): Promise<ProjectMilestoneRow[]> {
    const wbs = await ownedProjectWbs(actor, actor.holdingSlug, projectId);
    return wbs?.milestones ?? [];
}

/** Explicit native-name export for consumers switching off the TS reader path. */
export const nativeProjectMilestones = listProjectMilestones;
