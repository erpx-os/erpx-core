import { nativePrepare } from '@erpx/identity-access-server/public/native-identity-write';
import { executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead ,planIdentityStatement} from './native-control-read-plan';
import { createDirectoryUser, createDirectorySignIn, createDirectoryOidcUserInfo } from '@erpx/identity-access-server/application/directory-auth';
import { directorySubject } from '@erpx/identity-access-server/domain/auth';
import type { ConnectionRow } from '@erpx/identity-access-server/domain/directories';
import { iamThrottle } from "@erpx/identity-access-server/public/iam-throttle";
import "server-only";
import { z } from "zod";
import { decodeJwt } from "jose";
import { createAuthEndpoint, APIError } from "better-auth/api";
import { setSessionCookie } from "better-auth/cookies";
import type { GenericOAuthConfig } from "better-auth/plugins/generic-oauth";
import { runtimeEnv } from "../../../../../platform/runtime/server/src/public/runtime";
async function directoryUser(connectionId: string, externalId: string) {
    const {routedConnection}=await import('@erpx/identity-access-server/public/directory-lookup');
    let routed: Awaited<ReturnType<typeof routedConnection>>;
    return createDirectoryUser({ connection: async (id) => (routed = await routedConnection(id)).connection, synchronize: async () => {},  identity: async (connectionId, externalId, cutoff) => {
            const db = routed!.db;
            return await executeNativeFirst<{
                user_id: string;
            }>(db, await planIdentityControlRead('pc_iam_auth_directory_identity', [connectionId, externalId, cutoff]));
        }, now: Date.now, error: (code, message) => new APIError(code, { message }) })(connectionId, externalId);
}
export function directoryAuthPlugin() {
    return {
        id: "erpx-directory",
        endpoints: {
            directorySignIn: createAuthEndpoint("/directory/sign-in", {
                method: "POST",
                body: z.object({
                    connectionId: z.string().uuid(),
                    username: z.string().min(1).max(200),
                    password: z.string().min(1).max(1024),
                }),
            }, async (ctx) => {
                let native: {
                    routedConnection: typeof import("@erpx/identity-access-server/public/directory-lookup").routedConnection;
                    verifyLdapPassword: typeof import("@erpx/identity-access-server/public/iam-providers").verifyLdapPassword;
                };
                const result = await createDirectorySignIn<ConnectionRow, NonNullable<Awaited<ReturnType<typeof ctx.context.internalAdapter.findUserById>>>, NonNullable<Awaited<ReturnType<typeof ctx.context.internalAdapter.createSession>>>>({ throttle: (connectionId, username) => iamThrottle('directory', connectionId + ':' + username), connection: async (id) => { const { routedConnection } = await import('@erpx/identity-access-server/public/directory-lookup'); const { verifyLdapPassword } = await import('@erpx/identity-access-server/public/iam-providers'); native = { routedConnection, verifyLdapPassword }; return (await routedConnection(id)).connection; }, verify: (...args) => native.verifyLdapPassword(...args), approved: directoryUser, user: (id) => ctx.context.internalAdapter.findUserById(id), session: (id) => ctx.context.internalAdapter.createSession(id), error: (code, message) => new APIError(code, { message }) })(ctx.body);
                await setSessionCookie(ctx, result);
                return ctx.json({ success: true });
            }),
        },
    };
}
/** Register only the explicitly selected provider. An unavailable corporate issuer
 * must never prevent local sign-in, emergency recovery, or ordinary session reads. */
export async function directoryOidcConfig(id: string): Promise<GenericOAuthConfig> {
    const { routedConnection } = await import("@erpx/identity-access-server/public/directory-lookup");
    const { directorySecret } = await import("@erpx/identity-access-server/public/iam-providers");
    const { connection } = await routedConnection(id);
    if (connection.status !== "active" || connection.config.mode !== "oidc")
        throw new APIError("FORBIDDEN", {
            message: "This sign-in provider is unavailable.",
        });
    const secret = await directorySecret(connection.config, connection.id), issuer = connection.config.issuer!;
    return {
        providerId: `directory-${id}`,
        name: connection.name,
        clientId: connection.config.clientId!,
        clientSecret: secret.clientSecret,
        discoveryUrl: `${issuer.replace(/\/$/, "")}/.well-known/openid-configuration`,
        requireIdTokenVerification: true,
        pkce: true,
        scopes: ["openid", "profile", "email"],
        disableSignUp: true,
        disableImplicitSignUp: true,
        accountSubject: ({ profile }) => directorySubject(connection.provider, profile),
        getUserInfo: async (tokens) => createDirectoryOidcUserInfo({ decode: decodeJwt, bind: async (subject, externalId) => { await routedConnection(id); return !!await nativePrepare("w_cfbe146d6f66").bind(id, issuer, subject, externalId).first(); }, approved: (externalId) => directoryUser(id, externalId), user: async (userId) => {
                const env = await runtimeEnv();
                return planIdentityStatement(env.CONTROL_DB,'pc_directory_user_name_email',[userId]).first<{
                    name: string;
                    email: string;
                }>();
            } }, connection.provider, issuer, connection.config.tenantId)(tokens.idToken),
    };
}
import { localCredentialAllowed as credentialPolicy } from '@erpx/identity-access-server/domain/auth';
export async function localCredentialAllowed(userId: string) { return credentialPolicy(userId); }
