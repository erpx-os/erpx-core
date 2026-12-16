# Why central Account surfaces cannot be cut over to Axum yet

Recorded at remote tip `d185de22a259b0d7deff357c832a295acd4c9be5`, in response to the
instruction to cut the migrated Next.js backend routes over to Rust and delete them.

The Account profile and quick-access commands *are* migrated: their SQL,
authorization, transaction, CAS and the verified-recipient re-check all run in Rust
behind `POST/PATCH /api/v1/holdings/{slug}/account/profile` and
`/account/session-preferences`, and the retained TypeScript is a pure transport with
no SQL and no fallback. So the owner behaviour is done.

What is not done is the **route authority for the central Account host**, and that is
the specific reason the three Next route files per surface still exist.

## The finding

Every mounted owner route is keyed by an exact registered **Holding** host and slug:

- `platform/composition/src/native_lane_mounts.rs:260` builds the account profile read
  router from `holding.host` and `holding.registration.slug` for each configured
  Holding.
- `private_session_preferences_http.rs::command_actor` resolves its target from
  `Host` + the URL slug, rejecting anything else with 404.

The central Account surface is served from `account-dev-erpx.jesadakorn.com`, which is
**not** a Holding host — it is the account host, a separate configured value
(`private_development_api.rs:336 account_host`, and
`private_development_api.rs:789 OASIS_DEMO_ACCOUNT_HOST`). So a browser request to
`account-dev-erpx.jesadakorn.com/api/v1/account/profile` cannot match any mounted
target, and the dev gateway's native-path cutover
(`scripts/local/native-api-paths.json` → `ERPX_DEV_NATIVE_PATHS` /
`ERPX_DEV_NATIVE_REWRITES`, matched by `scripts/local/native-api-proxy.ts:31`) has
nothing to route it to.

This is why the earlier worker recorded, correctly, that
`public/account-preferences.ts` remains the seam those routes import: the TypeScript
transport is what translates the central account Host into the holding-scoped native
call. It carries no owner SQL and no payload shaping, so it satisfies the plan's
non-business-gateway condition, but it does keep the Next route files alive.

## What is therefore still required before any of these route files can be deleted

1. Register an **account-host target** for the two account routes, so
   `POST/PATCH /api/v1/holdings/{slug}/account/profile` and
   `/account/session-preferences` also answer on the central account host, exactly as
   the mounted device-account and time-preference routes already do.
2. Add the surface to `scripts/local/native-api-paths.json` as `platformPrefixes`
   entries for the account host, with `rewrites` mapping the browser path onto the
   native path if the native path keeps its holding segment.
3. Then delete the three Next route files per surface
   (`apps/account/...`, `apps/compat/...`, `products/account/ui/...`) and record
   `retirement:next-routes` with the before/after count, which is the gate that has
   not moved once this session (1020 at baseline, 1020 now).

Step 1 is a composition change in `platform/composition/src/private_development_api.rs`
and `modules/identity-access/server/src/adapters/account_profile_http.rs`, not a config
change, so it is the real prerequisite rather than a formality.