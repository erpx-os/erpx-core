import {workflowFinalOwnerProjections as identityaccessFinalOwnerProjections} from "@erpx/identity-access-server/public/workflow-final-owner-projections";
import {approverUnionProjectionSql} from './json-each-sources';
import contract from '../workflow-read-fragments-sql.json' with { type: 'json' };
const identityaccessFinalSources=identityaccessFinalOwnerProjections();
import type {ApprovalKind} from '@erpx/workflow-server/domain/approvals';
export function participantSql(
  kind: ApprovalKind,
  alias: string,
  userParameter = "?",
  activeAssignment?: string,
) {
  const roleCheck=activeAssignment ? contract.participantRoleCheck.split('{from}').join(identityaccessFinalSources.approval_participant_projection_assignments_aa_from).split('{active}').join(activeAssignment) : "";
  return contract.participant.split('{kind}').join(kind).split('{alias}').join(alias).split('{user}').join(userParameter).split('{union}').join(approverUnionProjectionSql('step')).split('{role}').join(roleCheck);
}
