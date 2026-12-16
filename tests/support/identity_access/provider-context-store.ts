import 'server-only';
import { nativeProviderContextRead, nativeProviderContextSelect } from '@erpx/identity-access-server/adapters/provider-context-native';
import type { ProviderContextSelection, ProviderContextSeed } from '@erpx/identity-access-ui/lib/provider-context';

type Actor = { userId: string; sessionId: string; selectedCookie: string | null; audience?: string; remember?: boolean };

/** Test-support facade over the native owner. The runtime store was deleted;
 * this keeps the small read/select shape used by the retained commercial
 * concurrency oracle while every SQL statement and transaction stays in Rust. */
export function providerContextStore(_owner: unknown, actor: Actor) {
  const nativeActor = {
    userId: actor.userId,
    sessionId: actor.sessionId,
    selectedCookie: actor.selectedCookie,
    audience: actor.audience,
  };
  return {
    read: (): Promise<ProviderContextSeed> => nativeProviderContextRead(nativeActor),
    select: (input: ProviderContextSelection, key: string): Promise<ProviderContextSeed> =>
      nativeProviderContextSelect(nativeActor, input, key, Boolean(actor.remember)),
  };
}
