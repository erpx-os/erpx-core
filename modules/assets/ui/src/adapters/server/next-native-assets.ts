import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';
import type { NativeAssetsReadInput } from './native-assets';
import type { NativeAssetDetail, NativeAssetWorkspace } from '../../lib/asset-view';

/** One actual Next request snapshot. No preliminary session query or cached
 * cross-request actor is created here. */
export function createNextNativeAssetsReader(
  read: (
    incoming: Pick<Headers, 'get'>,
    input: NativeAssetsReadInput,
    signal?: AbortSignal,
  ) => Promise<NativeAssetWorkspace>,
) {
  return async (input: NativeAssetsReadInput, signal?: AbortSignal) =>
    read((await currentSession()).requestHeaders, input, signal);
}

export function createNextNativeAssetsDetailReader(
  detail: (
    incoming: Pick<Headers, 'get'>,
    input: NativeAssetsReadInput & { id: string },
    signal?: AbortSignal,
  ) => Promise<NativeAssetDetail>,
) {
  return async (input: NativeAssetsReadInput & { id: string }, signal?: AbortSignal) =>
    detail((await currentSession()).requestHeaders, input, signal);
}
