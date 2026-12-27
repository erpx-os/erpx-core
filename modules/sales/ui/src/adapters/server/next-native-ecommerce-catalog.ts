import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';
import type {
  NativeEcommerceCatalog,
  NativeEcommerceCatalogReadInput,
} from '../../public/native-ecommerce-catalog';

export function createNextNativeEcommerceCatalogReader(
  read: (
    incoming: Pick<Headers, 'get'>,
    input: NativeEcommerceCatalogReadInput,
    signal?: AbortSignal,
  ) => Promise<NativeEcommerceCatalog>,
) {
  return async (input: NativeEcommerceCatalogReadInput, signal?: AbortSignal) =>
    read((await currentSession()).requestHeaders, input, signal);
}
