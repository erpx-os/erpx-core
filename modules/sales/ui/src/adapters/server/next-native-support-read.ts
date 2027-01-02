import 'server-only';
import { currentSession, type WorkContext } from '@erpx/identity-access-server/public/authorization';

/** WorkContext-backed boundary for the mounted native Support read port. */
export function createNextNativeSupportReader(actor: WorkContext) {
  return async <T>(
    load: (incoming: Headers, holdingSlug: string) => Promise<T>,
  ): Promise<T> => load((await currentSession()).requestHeaders, actor.holdingSlug);
}
