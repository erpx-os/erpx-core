import 'server-only';
import { headers } from 'next/headers';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { LearningPurchaseControls } from '@erpx/learning-server/public/purchases';
import {
  createNativeLearningClient,
  nativeLearningConfiguration,
  nativeLearningFailure,
  NativeLearningError,
  type NativeLearningDetail,
  type NativeLearningPageContext,
  type NativeLearningReadInput,
  type NativeLearningWorkspace,
} from '@erpx/learning-server/public/native-learning';

export { nativeLearningAvailable, nativeLearningFailure } from '@erpx/learning-server/public/native-learning';
export type {
  NativeLearningAssignment,
  NativeLearningCertificate,
  NativeLearningCourse,
  NativeLearningDetail,
  NativeLearningEligibilityCertificate,
  NativeLearningEligibilityConsumption,
  NativeLearningEligibilityFacts,
  NativeLearningEvent,
  NativeLearningHandoff,
  NativeLearningPerson,
  NativeLearningWorkspace,
} from '@erpx/learning-server/public/native-learning';

export type NativeLearningPageWorkspace = NativeLearningWorkspace & {
  purchases?: LearningPurchaseControls;
};
export type NativeLearningPageDetail = NativeLearningDetail & {
  purchases?: LearningPurchaseControls;
};

function pageContext(actor: WorkContext): NativeLearningPageContext {
  if (!actor.authority || !actor.iam)
    throw new NativeLearningError('NATIVE_LEARNING_CONTEXT_CHANGED');
  return {
    userId: actor.userId,
    holdingId: actor.holdingId,
    holdingSlug: actor.holdingSlug,
    companyId: actor.companyId,
    branchId: actor.branchId,
    departmentId: actor.departmentId,
    assignmentId: actor.assignmentId,
    role: actor.role,
    assignmentScope: actor.assignmentScope,
    scope: actor.scope,
    authority: actor.authority,
    modules: actor.modules,
    iam: actor.iam,
  };
}

function expected(context: NativeLearningPageContext) {
  if (!context.authority || !context.iam)
    throw new NativeLearningError('NATIVE_LEARNING_CONTEXT_CHANGED');
  return {
    companyId: context.companyId,
    assignmentId: context.assignmentId,
    revision: context.authority.revision,
    assignmentVersion: context.authority.assignmentVersion,
  } as const;
}

function scope(context: NativeLearningPageContext) {
  return {
    branchSlug: context.scope.kind === 'holding' ? undefined : context.scope.branchSlug,
    departmentSlug:
      context.scope.kind === 'department' ? context.scope.departmentSlug : undefined,
  };
}

function client() {
  try {
    const raw = process.env.ERPX_NATIVE_LEARNING_CONFIG;
    if (raw === undefined)
      throw new NativeLearningError('NATIVE_LEARNING_CONFIGURATION_INVALID');
    return createNativeLearningClient(nativeLearningConfiguration(raw));
  } catch (error) {
    const failure = nativeLearningFailure(error);
    if (failure) throw new ApiError(failure.status, failure.code, failure.message);
    throw error;
  }
}

function readInput(
  context: NativeLearningPageContext,
  personal = false,
): NativeLearningReadInput {
  return {
    holdingSlug: context.holdingSlug,
    personal,
    ...scope(context),
    expected: expected(context),
  };
}

/**
 * Native Learning page reads. Purchase preflight and result redaction are
 * fused into the native root reads, so the payload (including `purchases`
 * when the native owner sends it) passes through unchanged. An unset
 * configuration is a bounded failure rather than a TypeScript fallback.
 */
export async function nativeLearningWorkspacePage(
  actor: WorkContext,
  personal = false,
): Promise<NativeLearningPageWorkspace> {
  const native = client();
  const context = pageContext(actor);
  const input = readInput(context, personal);
  try {
    return await native.workspace(await headers(), context, input);
  } catch (error) {
    const failure = nativeLearningFailure(error);
    if (failure) throw new ApiError(failure.status, failure.code, failure.message);
    throw error;
  }
}

export async function nativeLearningDetailPage(
  actor: WorkContext,
  id: string,
): Promise<NativeLearningPageDetail> {
  const native = client();
  const context = pageContext(actor);
  const input = readInput(context);
  try {
    return await native.detail(await headers(), context, id, input);
  } catch (error) {
    const failure = nativeLearningFailure(error);
    if (failure) throw new ApiError(failure.status, failure.code, failure.message);
    throw error;
  }
}
