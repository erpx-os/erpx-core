import 'server-only';
import {
  createNativeAssetsClient,
  nativeAssetsConfiguration,
  NativeAssetsError,
  type NativeAssetsPageContext,
} from './native-assets';
import type { NativeAssetDetail, NativeAssetWorkspace } from '../../lib/asset-view';
import {
  createNextNativeAssetsDetailReader,
  createNextNativeAssetsReader,
} from './next-native-assets';

function expected(actor: NativeAssetsPageContext) {
  const authority = actor.authority;
  if (!authority || !actor.iam) throw new NativeAssetsError('NATIVE_ASSETS_CONTEXT_CHANGED');
  return {
    companyId: actor.companyId,
    assignmentId: actor.assignmentId,
    revision: authority.revision,
    assignmentVersion: authority.assignmentVersion,
  } as const;
}

function scope(actor: NativeAssetsPageContext) {
  return {
    branchSlug: actor.scope.kind === 'holding' ? undefined : actor.scope.branchSlug,
    departmentSlug: actor.scope.kind === 'department' ? actor.scope.departmentSlug : undefined,
  };
}

function client() {
  const raw = process.env.ERPX_NATIVE_ASSETS_CONFIG;
  if (raw === undefined) return undefined;
  return createNativeAssetsClient(nativeAssetsConfiguration(raw));
}

/** Explicit opt-in; an invalid configuration or failed native read never falls
 * back silently to the replaced TypeScript asset reader. */
export async function nativeAssetWorkspace(
  actor: NativeAssetsPageContext,
  holdingSlug: string,
): Promise<NativeAssetWorkspace | undefined> {
  const native = client();
  if (!native) return undefined;
  if (actor.holdingSlug !== holdingSlug) throw new NativeAssetsError('NATIVE_ASSETS_CONTEXT_CHANGED');
  const read = native.read;
  return createNextNativeAssetsReader((incoming, input, signal) =>
    read(incoming, actor, input, signal),
  )({ holdingSlug, ...scope(actor), expected: expected(actor) });
}

export async function nativeAssetDetail(
  actor: NativeAssetsPageContext,
  holdingSlug: string,
  id: string,
): Promise<NativeAssetDetail | undefined> {
  const native = client();
  if (!native) return undefined;
  if (actor.holdingSlug !== holdingSlug) throw new NativeAssetsError('NATIVE_ASSETS_CONTEXT_CHANGED');
  if (typeof id !== 'string' || id.length === 0 || id.length > 200)
    throw new NativeAssetsError('NATIVE_ASSETS_REQUEST_INVALID');
  const detail = native.detail;
  return createNextNativeAssetsDetailReader((incoming, input, signal) =>
    detail(incoming, actor, input, signal),
  )({ holdingSlug, id, ...scope(actor), expected: expected(actor) });
}
