import {workflowFinalOwnerProjections as identityaccessFinalOwnerProjections} from "@erpx/identity-access-server/public/workflow-final-owner-projections";
import {approverUnionProjectionSql} from './json-each-sources';
import { nativeWorkflowFragmentSql } from './native-workflow-read';
import type {ApprovalKind} from '@erpx/workflow-server/domain/approvals';
export async function participantSql(
  kind: ApprovalKind,
  alias: string,
  userParameter = "?",
  activeAssignment?: string,
): Promise<string> {
  const [union, identityFinal] = await Promise.all([
    approverUnionProjectionSql('step'),
    activeAssignment ? identityaccessFinalOwnerProjections() : undefined,
  ]);
  const roleCheck = activeAssignment
    ? await nativeWorkflowFragmentSql('wf_native_frag_participant_role_check', [
        identityFinal!.approval_participant_projection_assignments_aa_from,
        activeAssignment,
      ])
    : "";
  return nativeWorkflowFragmentSql('wf_native_frag_participant', [kind, alias, userParameter, union, roleCheck]);
}
