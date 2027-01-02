import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';
import type {
  NativeMarketingCampaignReadInput,
  NativeMarketingCampaignReport,
} from '../../public/native-marketing-campaign';

export function createNextNativeMarketingCampaignReader(
  read: (
    incoming: Pick<Headers, 'get'>,
    input: NativeMarketingCampaignReadInput,
    signal?: AbortSignal,
  ) => Promise<NativeMarketingCampaignReport>,
) {
  return async (input: NativeMarketingCampaignReadInput, signal?: AbortSignal) =>
    read((await currentSession()).requestHeaders, input, signal);
}
