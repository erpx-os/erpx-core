import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';

export async function readNativeProject<T>(
  read: (incoming: Pick<Headers, 'get'>) => Promise<T>,
): Promise<T> {
  return read((await currentSession()).requestHeaders);
}
