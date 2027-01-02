import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';
import type {
  NativeCustomerTimelinePage,
  NativeCustomerTimelineReadInput,
} from '../../public/native-customer-timeline';

export function createNextNativeCustomerTimelineReader(
  read: (
    incoming: Pick<Headers, 'get'>,
    input: NativeCustomerTimelineReadInput,
    signal?: AbortSignal,
  ) => Promise<NativeCustomerTimelinePage>,
) {
  return async (input: NativeCustomerTimelineReadInput, signal?: AbortSignal) =>
    read((await currentSession()).requestHeaders, input, signal);
}
