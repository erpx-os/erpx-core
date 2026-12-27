import 'server-only';
import { headers } from 'next/headers';

export async function readNativeProject<T>(
  read: (incoming: Pick<Headers, 'get'>) => Promise<T>,
): Promise<T> {
  return read(await headers());
}
