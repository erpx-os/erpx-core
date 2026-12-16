/** Owner vocabulary for the Account profile and personal preferences.
 *
 * The zod input schemas that used to live here moved to the native owner:
 * `account_profile_http.rs` pins `ProfileCommand`/`PreferenceCommand` with the
 * identical bounds, control-character rule and error codes. Only the pure
 * projection vocabulary stays in TypeScript, because the retained SSR readers
 * (`account-profile.ts`, `account-preference-snapshot.ts`) and the native
 * transport contracts still reference it. */
export type AccountPreferences = { language: "en" | "th"; appearance: "system" | "light" | "dark"; version: number };
export type AccountProfile = { name: string; email: string; preferences: AccountPreferences };
export const defaultAccountPreferences: AccountPreferences = { language: "en", appearance: "system", version: 0 };
export type AccountPreferenceSnapshot = { key: string; preference: AccountPreferences | undefined };