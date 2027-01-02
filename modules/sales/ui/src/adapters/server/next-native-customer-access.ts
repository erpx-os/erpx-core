import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';

/** Resolves the retained incoming headers for a native owner call. */
export function createNextNativeCustomerAccessReader() {
  return async <T>(
    load: (incoming: Pick<Headers, 'get'>, signal?: AbortSignal) => Promise<T>,
    signal?: AbortSignal,
  ): Promise<T> => load((await currentSession()).requestHeaders, signal);
}
