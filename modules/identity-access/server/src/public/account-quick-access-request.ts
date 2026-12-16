import type { AccountQuickAccessArea } from "@erpx/identity-access-server/domain/account-quick-access";
import type { QuickAccessChange } from "@erpx/identity-access-server/adapters/native-quick-access";

/** Type-only compatibility for downstream `typeof` projections; no runtime
 * TypeScript reader remains. The mounted native session-preference routes
 * (`POST .../account/session-preferences/read` and
 * `PATCH .../account/session-preferences`, private_session_preferences_http)
 * own the quick-access preference read and change. */
export declare const accountQuickAccessRequest: (request: Request, area: AccountQuickAccessArea, change?: QuickAccessChange) => Promise<{ pinnedIds: string[] | null; version: number }>;
