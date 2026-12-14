import 'server-only';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import {
  createNativeTalentClient,
  nativeTalentAvailable,
  nativeTalentConfiguration,
  NativeTalentError,
  type NativeTalentPageContext,
  type NativeTalentReadInput,
  type NativeTalentEntityReceipt,
  type NativeTalentPageApplicationRow,
  type NativeTalentPageCandidateRow,
  type NativeTalentPagePersonRow,
  type NativeTalentPagePurchaseControl,
  type NativeTalentPageRequisitionRow,
  type NativeTalentPageWorkspace,
  type NativeTalentReceipt,
  type NativeTalentWorkspace,
} from './native-talent-requisition';
import { createNextNativeTalentReader } from '../adapters/server/next-native-talent';

export { nativeTalentAvailable, nativeTalentAvailable as nativeTalentLifecycleAvailable };
export type {
  NativeTalentDetail,
  NativeTalentEntityReceipt,
  NativeTalentPageApplicationRow,
  NativeTalentPageCandidateRow,
  NativeTalentPageContext,
  NativeTalentPagePersonRow,
  NativeTalentPagePurchaseControl,
  NativeTalentPageRequisitionRow,
  NativeTalentPageWorkspace,
  NativeTalentReceipt,
  NativeTalentWorkspace,
} from './native-talent-requisition';

const changeActions = new Set(['approve', 'reject', 'open', 'close', 'cancel']);
const settleActions = new Set(['reject', 'close', 'cancel']);

/** Retained WorkContext render input; the native owner still re-checks scope. */
function nativeTalentPageContext(actor: WorkContext): NativeTalentPageContext {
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

function expected(context: NativeTalentPageContext) {
  if (!context.authority || !context.iam)
    throw new NativeTalentError('NATIVE_TALENT_CONTEXT_CHANGED');
  return {
    companyId: context.companyId,
    assignmentId: context.assignmentId,
    revision: context.authority.revision,
    assignmentVersion: context.authority.assignmentVersion,
  } as const;
}

function scope(context: NativeTalentPageContext) {
  return {
    branchSlug: context.scope.kind === 'holding' ? undefined : context.scope.branchSlug,
    departmentSlug:
      context.scope.kind === 'department' ? context.scope.departmentSlug : undefined,
  };
}

function client() {
  const raw = process.env.ERPX_NATIVE_TALENT_CONFIG;
  if (raw === undefined) return undefined;
  try {
    return createNativeTalentClient(nativeTalentConfiguration(raw));
  } catch (error) {
    const failure = nativeTalentFailure(error);
    if (failure) throw new ApiError(failure.status, failure.code, failure.message);
    throw error;
  }
}

function readInput(actor: NativeTalentPageContext): NativeTalentReadInput {
  return {
    holdingSlug: actor.holdingSlug,
    ...scope(actor),
    expected: expected(actor),
  };
}

const text = (value: unknown, minimum: number, maximum: number): value is string =>
  typeof value === 'string' &&
  [...value].length >= minimum &&
  new TextEncoder().encode(value).length <= maximum;
const date = (value: unknown): value is string => {
  if (typeof value !== 'string') return false;
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (!match) return false;
  const year = Number(match[1]),
    month = Number(match[2]),
    day = Number(match[3]);
  const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
  const days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
  return month >= 1 && month <= 12 && day >= 1 && day <= days[month - 1]!;
};

function createBody(input: Record<string, unknown>): string {
  if (
    !text(input.jobTitle, 2, 160) ||
    !Number.isInteger(input.openings) ||
    Number(input.openings) < 1 ||
    Number(input.openings) > 1_000 ||
    !date(input.targetStartDate) ||
    !text(input.description, 3, 3_000)
  )
    throw new ApiError(
      422,
      'TALENT_REQUISITION_INVALID',
      'Review the requisition details and try again.',
    );
  return JSON.stringify({
    jobTitle: input.jobTitle,
    openings: input.openings,
    targetStartDate: input.targetStartDate,
    description: input.description,
  });
}

function changeBody(input: Record<string, unknown>): string {
  if (
    typeof input.action !== 'string' ||
    !changeActions.has(input.action) ||
    !Number.isInteger(input.expectedVersion) ||
    Number(input.expectedVersion) < 1 ||
    !text(input.reason, 3, 3_000)
  )
    throw new ApiError(
      422,
      'TALENT_REQUISITION_INVALID',
      'Review the requisition change and try again.',
    );
  return JSON.stringify({
    action: input.action,
    expectedVersion: input.expectedVersion,
    reason: input.reason,
  });
}

/**
 * Fresh purchase controls from the native workspace read. The mounted
 * owner re-checks current authority and resolves every capability's
 * control before returning the page payload; disabled enforcement
 * omits `purchases`, which admits every command exactly as the
 * retired TypeScript controls resolution did.
 */
async function freshPurchaseControls(actor: WorkContext) {
  try {
    return (await nativeTalentWorkspacePage(actor)).purchases;
  } catch (error) {
    const failure = nativeTalentFailure(error);
    if (failure) throw new ApiError(failure.status, failure.code, failure.message);
    if (error instanceof NativeTalentError)
      throw new ApiError(503, 'NATIVE_TALENT_UNAVAILABLE', 'The native Talent service is unavailable.');
    throw error;
  }
}

async function purchasePreflight(
  actor: WorkContext,
  action: string | undefined,
): Promise<void> {
  const purchases = await freshPurchaseControls(actor);
  if (!purchases) return;
  const capability = purchases['recruit.positions'];
  const allowed =
    action === undefined
      ? capability?.newWork
      : settleActions.has(action)
        ? capability?.settleExisting
        : capability?.newWork;
  if (!allowed)
    throw new ApiError(
      403,
      'TALENT_PURCHASE_REQUIRED',
      'Your current Company package does not include this Recruitment requisition command.',
    );
}

/**
 * Native requisition workspace rows. An unset configuration fails closed;
 * once configured, an invalid or failed native read is surfaced and never
 * silently replaced.
 */
export async function nativeTalentWorkspace(
  actor: WorkContext,
): Promise<NativeTalentWorkspace> {
  const native = client();
  if (!native)
    throw new ApiError(503, 'NATIVE_TALENT_UNAVAILABLE', 'The native Talent service is unavailable.');
  const context = nativeTalentPageContext(actor);
  const input = readInput(context);
  try {
    return await createNextNativeTalentReader()((incoming, signal) =>
      native.workspace(incoming, context, input, signal),
    );
  } catch (error) {
    const failure = nativeTalentFailure(error);
    if (failure) throw new ApiError(failure.status, failure.code, failure.message);
    throw error;
  }
}

/**
 * Native Talent workspace page read (all four lists plus the retained
 * wrapper's `canWrite`/`purchases` presentation from the native
 * composition). An unset configuration fails closed; there is no
 * TypeScript fallback for the workspace rows.
 */
export async function nativeTalentWorkspacePage(
  actor: WorkContext,
): Promise<NativeTalentPageWorkspace> {
  const native = client();
  if (!native)
    throw new ApiError(503, 'NATIVE_TALENT_UNAVAILABLE', 'The native Talent service is unavailable.');
  const context = nativeTalentPageContext(actor);
  const input = readInput(context);
  try {
    return await createNextNativeTalentReader()((incoming, signal) =>
      native.fullWorkspace(incoming, context, input, signal),
    );
  } catch (error) {
    const failure = nativeTalentFailure(error);
    if (failure) throw new ApiError(failure.status, failure.code, failure.message);
    throw error;
  }
}

/**
 * Native requisition create/change command. Returns undefined when the
 * input belongs to another retained Talent action (candidate, application,
 * proposal, offer, privacy); an unset configuration fails closed for the
 * requisition entity. A configured eligible command never falls back on
 * failure.
 */
export async function nativeTalentRequisitionCommand(
  actor: WorkContext,
  input: Record<string, unknown>,
  key: string,
): Promise<NativeTalentReceipt | undefined> {
  if (input.entity !== 'requisition') return undefined;
  const native = client();
  if (!native)
    throw new ApiError(503, 'NATIVE_TALENT_UNAVAILABLE', 'The native Talent service is unavailable.');
  const context = nativeTalentPageContext(actor);
  const readContext = readInput(context);
  const id = typeof input.id === 'string' ? input.id : undefined;
  const action = typeof input.action === 'string' ? input.action : undefined;
  if (id === undefined && action !== undefined)
    throw new ApiError(
      422,
      'TALENT_REQUISITION_INVALID',
      'A new requisition does not accept a transition action.',
    );
  if (id !== undefined && (action === undefined || !changeActions.has(action)))
    throw new ApiError(
      422,
      'TALENT_REQUISITION_INVALID',
      'Choose a registered requisition transition.',
    );
  await purchasePreflight(actor, id === undefined ? undefined : action);
  try {
    if (id === undefined) {
      const body = createBody(input);
      return await createNextNativeTalentReader()((incoming, signal) =>
        native.create(incoming, context, body, key, readContext, signal),
      );
    }
    const body = changeBody(input);
    return await createNextNativeTalentReader()((incoming, signal) =>
      native.change(incoming, context, id, body, key, readContext, signal),
    );
  } catch (error) {
    if (error instanceof ApiError) throw error;
    const failure = nativeTalentFailure(error);
    if (failure) throw new ApiError(failure.status, failure.code, failure.message);
    throw error;
  }
}

const lifecycleCapabilities: Record<string, string | undefined> = {
  candidate: 'recruit.candidates',
  application: 'recruit.applications',
  proposal: 'recruit.applications',
  offer: 'recruit.offers',
};
const lifecycleSettleActions = new Set([
  'withdraw',
  'decline',
  'reject',
  'reject-proposal',
  'close',
  'cancel',
  'reassign',
  'accept-offer',
]);

async function lifecyclePurchasePreflight(
  actor: WorkContext,
  entity: string,
  action: string | undefined,
): Promise<void> {
  const capability = lifecycleCapabilities[entity];
  if (!capability) return;
  const purchases = await freshPurchaseControls(actor);
  if (!purchases) return;
  const allowed =
    action && lifecycleSettleActions.has(action)
      ? purchases[capability]?.settleExisting
      : purchases[capability]?.newWork;
  if (!allowed)
    throw new ApiError(
      403,
      'TALENT_PURCHASE_REQUIRED',
      'Your current Company package does not include this Recruitment command.',
    );
}

function lifecycleFailure(error: unknown): never {
  if (error instanceof ApiError) throw error;
  if (
    error instanceof NativeTalentError &&
    error.code === 'TALENT_CANDIDATE_IDEMPOTENCY_CONFLICT'
  )
    throw new ApiError(
      409,
      'IDEMPOTENCY_CONFLICT',
      'This command key belongs to a different request.',
    );
  const failure = nativeTalentFailure(error);
  if (failure) throw new ApiError(failure.status, failure.code, failure.message);
  throw error;
}

export async function nativeCandidatePrivacyCommand(
  request: Request,
  actor: WorkContext,
  id: string,
  input: Readonly<{
    action: 'hold' | 'release' | 'withdraw' | 'erase';
    expectedVersion: number;
    reason: string;
  }>,
  key: string,
): Promise<NativeTalentEntityReceipt> {
  const native = client();
  if (!native)
    throw new ApiError(503, 'NATIVE_TALENT_UNAVAILABLE', 'The native Talent service is unavailable.');
  const context = nativeTalentPageContext(actor);
  try {
    return await native.command(
      request.headers,
      context,
      'candidate-privacy',
      id,
      JSON.stringify(input),
      key,
      readInput(context),
    );
  } catch (error) {
    return lifecycleFailure(error);
  }
}

export async function nativeTalentLifecycleCommand(
  request: Request,
  actor: WorkContext,
  holdingSlug: string,
  input: Record<string, unknown>,
  key: string,
): Promise<NativeTalentEntityReceipt | undefined> {
  const entity = input.entity;
  const id = typeof input.id === 'string' && input.id.length > 0 ? input.id : null;
  if (entity === 'candidate-privacy') {
    if (!id) return undefined;
    const { entity: _entity, id: _id, ...body } = input;
    void _entity;
    void _id;
    return nativeCandidatePrivacyCommand(
      request,
      actor,
      id,
      body as Readonly<{
        action: 'hold' | 'release' | 'withdraw' | 'erase';
        expectedVersion: number;
        reason: string;
      }>,
      key,
    );
  }
  if (
    entity !== 'candidate' &&
    entity !== 'application' &&
    entity !== 'proposal' &&
    entity !== 'offer'
  )
    return undefined;
  if (holdingSlug !== actor.holdingSlug)
    throw new ApiError(
      409,
      'WORK_CONTEXT_CHANGED',
      'Your work role changed. Reload and review before retrying.',
    );
  if (!actor.authority)
    throw new ApiError(
      409,
      'WORK_CONTEXT_CHANGED',
      'Your work role changed. Reload and review before retrying.',
    );
  const native = client();
  if (!native)
    throw new ApiError(503, 'NATIVE_TALENT_UNAVAILABLE', 'The native Talent service is unavailable.');
  const action = typeof input.action === 'string' ? input.action : undefined;
  await lifecyclePurchasePreflight(actor, entity, action);
  const { entity: _entity, id: _id, ...body } = input;
  void _entity;
  void _id;
  const context = nativeTalentPageContext(actor);
  try {
    return await native.command(
      request.headers,
      context,
      entity,
      id,
      JSON.stringify(body),
      key,
      readInput(context),
    );
  } catch (error) {
    return lifecycleFailure(error);
  }
}

/** Bounded failure policy for the retained page/route error handling. */
export function nativeTalentFailure(
  error: unknown,
): { status: number; code: string; message: string } | undefined {
  if (!(error instanceof NativeTalentError)) return undefined;
  if (error.code === 'NATIVE_TALENT_CONTEXT_CHANGED')
    return {
      status: 409,
      code: 'WORK_CONTEXT_CHANGED',
      message: 'Your work role changed. Reload and review before retrying.',
    };
  if (error.status === 401)
    return { status: 401, code: 'UNAUTHENTICATED', message: 'Sign in to continue.' };
  if (error.status === 403)
    return {
      status: 403,
      code: error.code === 'NATIVE_TALENT_UNAVAILABLE' ? 'FORBIDDEN' : error.code,
      message: error.message,
    };
  if (error.status === 404)
    return {
      status: 404,
      code: 'NOT_FOUND',
      message: 'The requisition is not available in this scope.',
    };
  if (error.status === 409) return { status: 409, code: error.code, message: error.message };
  if (error.status === 422) return { status: 422, code: error.code, message: error.message };
  if (error.status === 503)
    return {
      status: 503,
      code: 'NATIVE_TALENT_UNAVAILABLE',
      message: 'The native Talent service is unavailable.',
    };
  if (error.code === 'NATIVE_TALENT_CONFIGURATION_INVALID')
    return {
      status: 503,
      code: 'NATIVE_TALENT_UNAVAILABLE',
      message: 'The native Talent reader is unavailable.',
    };
  if (error.code === 'NATIVE_TALENT_REQUEST_INVALID')
    return {
      status: 422,
      code: 'TALENT_REQUISITION_INVALID',
      message: 'Review the requisition request.',
    };
  if (
    error.code === 'NATIVE_TALENT_AUTHORITY_INVALID' ||
    error.code === 'NATIVE_TALENT_COOKIE_LIMIT' ||
    error.code === 'NATIVE_TALENT_RESPONSE_INVALID' ||
    error.code === 'NATIVE_TALENT_RESPONSE_LIMIT'
  )
    return {
      status: 503,
      code: 'NATIVE_TALENT_UNAVAILABLE',
      message: 'The native Talent reader is unavailable.',
    };
  return undefined;
}
