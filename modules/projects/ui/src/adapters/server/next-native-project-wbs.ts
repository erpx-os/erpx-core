import 'server-only';
import {
  NativeProjectsError,
  type NativeProjectsPageContext,
  type NativeProjectWbsReadInput,
} from '../../public/native-project-wbs';

export function projectWbsInput(
  actor: NativeProjectsPageContext,
  holdingSlug: string,
): NativeProjectWbsReadInput {
  const authority = actor.authority;
  if (actor.holdingSlug !== holdingSlug || !authority || !actor.iam)
    throw new NativeProjectsError('NATIVE_PROJECTS_CONTEXT_CHANGED');
  return {
    holdingSlug,
    branchSlug: actor.scope.kind === 'holding' ? undefined : actor.scope.branchSlug,
    departmentSlug: actor.scope.kind === 'department' ? actor.scope.departmentSlug : undefined,
    expected: {
      companyId: actor.companyId,
      assignmentId: actor.assignmentId,
      revision: authority.revision,
      assignmentVersion: authority.assignmentVersion,
    },
  };
}
