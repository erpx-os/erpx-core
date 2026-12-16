export const browserTransactionLifetime = 5 * 60_000;
export const singleUseGrantLifetime = 60_000;
export const sessionLifetime = 12 * 60 * 60_000;

export {safeProductReturnPath} from '@erpx/platform-contracts/product-return-path';

export type SsoSessionBinding = {
  sessionId: string;
  audience: string;
  environment: string;
  parentSessionId: string | null;
  authenticatedAt: number;
  absoluteExpiresAt: number;
};
export function bindingIsCurrent(binding: SsoSessionBinding, audience: string, environment: string, now: number) {
  return binding.audience === audience && binding.environment === environment &&
    binding.authenticatedAt <= now && binding.absoluteExpiresAt > now &&
    binding.absoluteExpiresAt <= binding.authenticatedAt + sessionLifetime;
}
