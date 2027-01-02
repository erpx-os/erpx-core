import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';
import type {
  NativeSalesDocumentsPage,
  NativeSalesDocumentsReadInput,
} from '../../public/native-sales-documents';

export function createNextNativeSalesDocumentsReader(
  read: (
    incoming: Pick<Headers, 'get'>,
    input: NativeSalesDocumentsReadInput,
    signal?: AbortSignal,
  ) => Promise<NativeSalesDocumentsPage>,
) {
  return async (input: NativeSalesDocumentsReadInput, signal?: AbortSignal) =>
    read((await currentSession()).requestHeaders, input, signal);
}
