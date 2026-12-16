import 'server-only';
import {
  createNativePlatformAdminClient,
  nativePlatformAdminConfiguration,
  NativePlatformAdminError,
  type NativePlatformAdminActor,
  type NativePlatformExecutiveQuery,
  type NativePlatformExecutiveSnapshot,
  type NativePlatformExecutiveSources,
  type NativePlatformMigrationResult,
  type NativePlatformOperationsSnapshot,
  type NativePlatformOperationsSummary,
  type NativePlatformRecoveryResult,
} from '../adapters/server/native-platform-administration';

export type PlatformAdminWorkInput = {
  userId: string;
  holdingId: string;
  holdingSlug: string;
  companyId: string;
  branchId: string | null;
  departmentId: string | null;
  assignmentId: string;
  authority?: { revision: number; assignmentVersion: number };
  modules: readonly string[];
  iam?: { permissions: readonly string[] };
};

export type PlatformAdminPlatformInput = {
  userId: string;
  assignmentId: string;
  role: string;
  modules?: readonly string[];
};

export function platformAdminActor(
  work: PlatformAdminWorkInput,
  platform: PlatformAdminPlatformInput,
): NativePlatformAdminActor {
  if (work.userId !== platform.userId)
    throw new NativePlatformAdminError('NATIVE_PLATFORM_ADMIN_CONTEXT_CHANGED');
  if (work.holdingId !== 'h003' || work.holdingSlug !== 'erpx')
    throw new NativePlatformAdminError('NATIVE_PLATFORM_ADMIN_CONTEXT_CHANGED');
  if (!['platform_admin', 'platform_auditor'].includes(platform.role))
    throw new NativePlatformAdminError('NATIVE_PLATFORM_ADMIN_CONTEXT_CHANGED');
  return {
    userId: work.userId,
    holdingId: work.holdingId,
    holdingSlug: work.holdingSlug,
    companyId: work.companyId,
    branchId: work.branchId,
    departmentId: work.departmentId,
    workAssignmentId: work.assignmentId,
    platformAssignmentId: platform.assignmentId,
    platformRole: platform.role,
    authority: work.authority,
    modules: work.modules,
    iam: work.iam,
  };
}

const configurationNames = [
  'ERPX_NATIVE_PLATFORM_ADMIN_CONFIG',
  'ERPX_NATIVE_PLATFORM_ADMINISTRATION_CONFIG',
] as const;

/** Trusted deployment input only. The short name stays canonical; the longer
 * name is accepted so deployment notes may use either label. */
function configurationValue(): string | undefined {
  for (const name of configurationNames) {
    const value = process.env[name];
    if (value !== undefined) return value;
  }
  return undefined;
}

/** Selector presence only; a configured failure never falls back to the retained reader. */
export function nativePlatformAdminAvailable(): boolean {
  return configurationValue() !== undefined;
}

function nativeClient() {
  const raw = configurationValue();
  if (raw === undefined) return undefined;
  return createNativePlatformAdminClient(nativePlatformAdminConfiguration(raw));
}

/** Native control-plane authority. Unset configuration is a hard failure, not a
 * reason to read the retired TypeScript projection. */
function requiredNativeClient() {
  const native = nativeClient();
  if (!native) throw new NativePlatformAdminError('NATIVE_PLATFORM_ADMIN_CONFIGURATION_INVALID');
  return native;
}

export async function nativePlatformOperationsForPresentation(
  work: PlatformAdminWorkInput,
  platform: PlatformAdminPlatformInput,
  incoming: Pick<Headers, 'get'>,
): Promise<NativePlatformOperationsSnapshot> {
  return requiredNativeClient().operations(incoming, platformAdminActor(work, platform));
}

export async function nativePlatformExecutiveForPresentation(
  work: PlatformAdminWorkInput,
  platform: PlatformAdminPlatformInput,
  incoming: Pick<Headers, 'get'>,
  query?: NativePlatformExecutiveQuery,
): Promise<NativePlatformExecutiveSnapshot> {
  return requiredNativeClient().executive(incoming, platformAdminActor(work, platform), query);
}

export async function nativePlatformExecutiveSourcesForPresentation(
  work: PlatformAdminWorkInput,
  platform: PlatformAdminPlatformInput,
  incoming: Pick<Headers, 'get'>,
  query: Required<Pick<NativePlatformExecutiveQuery, 'metric' | 'group' | 'from' | 'to'>> &
    Pick<NativePlatformExecutiveQuery, 'page'>,
): Promise<NativePlatformExecutiveSources> {
  return requiredNativeClient().executiveSources(incoming, platformAdminActor(work, platform), query);
}

export async function nativePlatformRecover(
  work: PlatformAdminWorkInput,
  platform: PlatformAdminPlatformInput,
  incoming: Pick<Headers, 'get'>,
  body: unknown,
  idempotencyKey: string,
): Promise<NativePlatformRecoveryResult> {
  return requiredNativeClient().recover(incoming, platformAdminActor(work, platform), body, idempotencyKey);
}

export async function nativePlatformMigrate(
  work: PlatformAdminWorkInput,
  platform: PlatformAdminPlatformInput,
  incoming: Pick<Headers, 'get'>,
  body: unknown,
  idempotencyKey: string,
): Promise<NativePlatformMigrationResult> {
  return requiredNativeClient().migrate(incoming, platformAdminActor(work, platform), body, idempotencyKey);
}

export { nativePlatformAdminFailure } from '../adapters/server/native-platform-administration';

export {
  nativePlatformIamActor,
  nativePlatformIamAvailable,
  nativePlatformIamCommand,
} from './native-platform-iam';
export {
  NativePlatformIamError,
  nativePlatformIamConfiguration,
  nativePlatformIamConfigured,
  nativePlatformIamFailure,
  type NativePlatformIamActor,
  type NativePlatformIamCommand,
} from '../adapters/server/native-platform-iam';

export {
  createNativePackageGrantsClient,
  nativePackageGrantsConfiguration,
  nativePackageGrantsConfigured,
  nativePackageGrantsFailure,
  NativePackageGrantsError,
  type NativePackageGrantActor,
} from '../adapters/server/native-platform-administration';
