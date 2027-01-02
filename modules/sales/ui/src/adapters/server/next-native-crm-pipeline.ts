import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';
import type {
  NativeCrmPipelinePage,
  NativeCrmPipelineReadInput,
} from '../../public/native-crm-pipeline';

export function createNextNativeCrmPipelineReader(
  read: (
    incoming: Pick<Headers, 'get'>,
    input: NativeCrmPipelineReadInput,
    signal?: AbortSignal,
  ) => Promise<NativeCrmPipelinePage>,
) {
  return async (input: NativeCrmPipelineReadInput, signal?: AbortSignal) =>
    read((await currentSession()).requestHeaders, input, signal);
}
