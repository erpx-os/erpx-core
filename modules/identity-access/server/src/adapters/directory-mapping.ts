import 'server-only';
import { executeNativeQuery } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';
import { z } from 'zod';
import type { PoolClient, QueryResult } from 'pg';
import type { PostgresDatabase } from '@erpx/platform-runtime-server/public/runtime/postgres';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { iamCommand } from '@erpx/identity-access-server/public/iam-transactions';
import type { IamActor } from '@erpx/identity-access-server/public/iam-context';
import { proposeIamReview } from '@erpx/identity-access-server/public/iam-service';
import { grantInput } from '@erpx/identity-access-server/public/iam-service';
import { validateIamGrant } from '@erpx/identity-access-server/public/iam-grants';
import { mappingInput } from '@erpx/identity-access-server/domain/directories';

export { mappingInput } from '@erpx/identity-access-server/domain/directories';

async function knownGroup(c: PoolClient, actor: IamActor, input: z.infer<typeof mappingInput>) {
  const plan = await planIdentityControlRead('pc_known_directory_group', [actor.companyId, input.connectionId, input.groupId]);
  return (await executeNativeQuery<QueryResult<Record<string, unknown>>>(c, plan)).rowCount;
}

// Local mirror of the identity iam-store JSON-field parse (iam-service-reads):
// on a raw client the preview `snapshot_json` arrives as a JSON string.
const iamJsonField = (row: Record<string, unknown>, key: string): Record<string, unknown> => typeof row[key] === "string" ? { ...row, [key]: JSON.parse(row[key] as string) } : row;

async function previewGroups(c: PoolClient, actor: IamActor, input: z.infer<typeof mappingInput>) {
  const row = (await executeNativeQuery<QueryResult<Record<string, unknown>>>(c, await planIdentityControlRead('pc_directory_mapping_preview', [input.connectionId, actor.companyId]))).rows[0];
  return row ? iamJsonField(row, 'snapshot_json') : null;
}

/** Propose one reviewed Directory group-to-role mapping. */
export async function proposeMapping(
  db: PostgresDatabase,
  actor: IamActor,
  input: z.infer<typeof mappingInput>,
  key: string,
) {
  return iamCommand(db, actor, key, 'mapping.propose', input, 'iam.manage', async (c) => {
    if (!(await knownGroup(c, actor, input))) {
      const preview = await previewGroups(c, actor, input);
      const groups = (preview?.snapshot_json as { groups?: { externalId?: string }[] } | undefined)?.groups ?? [];
      if (!groups.some((group) => group.externalId === input.groupId))
        throw new ApiError(404, 'GROUP_NOT_FOUND', 'Test and preview the selected group first.');
    }
    const grant = grantInput.parse({ ...input, userId: 'directory-mapping-target' });
    await validateIamGrant(c, actor, grant);
    return proposeIamReview(
      c,
      actor,
      'mapping.activate',
      {
        ...input,
        expectedRoleRevision: grant.expectedRoleRevision,
        parentId: actor.assignmentId,
      },
      input.reason,
    );
  });
}
