import 'server-only';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { nativeSocialTextStatements } from './native-social-text';
import type { Mention } from '@erpx/collaboration-server/public/rules/social-text';
import { captureJobAuthority } from '@erpx/identity-access-server/public/iam-jobs';
import { getRecordTitle, searchReferences } from '@erpx/records-server/public/native-records-detail';
import { runtimeEnv } from '../../../../../platform/runtime/server/src/public/runtime';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import {nativeOwnerReadAll} from './native-owner-read';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { createSocialTextApplication, type SocialTextRepository } from '@erpx/collaboration-server/application/social-text';
import { collaborationMentionPrincipals } from '@erpx/identity-access-server/public/collaboration-mention-principals';
import { collaborationTextSources as owner0 } from '@erpx/identity-access-server/public/collaboration-text-sources';
import { collaborationTextSources as owner1 } from '@erpx/agent-server/public/collaboration-text-sources';
async function inward<T>(action: () => Promise<T>) {
    try {
        return await action();
    }
    catch (error) {
        if (error instanceof ApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function exposed<T>(action: () => Promise<T>) {
    try {
        return await action();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}
/** Resolve the session cookie for a native Records read: the explicit caller
 * cookie wins; otherwise fall back to the current Next request cookie (the
 * route layers that cannot thread a parameter still run in request scope).
 * Outside request scope there is no cookie and the read fails closed. */
async function resolveCookie(explicit: string | null | undefined): Promise<string | null> {
    if (explicit) return explicit;
    try {
        const { headers } = await import('next/headers');
        return (await headers()).get('cookie');
    }
    catch {
        return null;
    }
}
function application(db: SqlDatabase, actor: WorkContext, cookie?: string | null) {
    const repository: SocialTextRepository<SqlStatement> = { async tagSuggestions(value: string, companyId: string, userId: string, now: number, now2: number) {
            return nativeOwnerReadAll<{
                tag: string;
            }>(db, 'system', 'social_text_tag_suggestions', [value, companyId, userId, now, now2]);
        }, ...nativeSocialTextStatements(db, actor),
     ...owner0(db), ...owner1(db) };
    return createSocialTextApplication({ repository, clock: { now: () => Date.now() }, identifiers: { next: () => crypto.randomUUID() }, mentionPrincipals: async (ids) => collaborationMentionPrincipals((await runtimeEnv()).CONTROL_DB, ids), getRecord: async (recordActor, module, id, recordCookie) => ({ title: await inward(async () => getRecordTitle(recordActor, module, id, await resolveCookie(recordCookie ?? cookie))) }), searchReferences: async (searchActor, query, searchCookie) => inward(async () => searchReferences(searchActor, query, await resolveCookie(searchCookie ?? cookie))), captureJobAuthority: (...args) => inward(() => captureJobAuthority(db, ...args)) });
}
function mentionPeople(db: SqlDatabase, actor: Pick<WorkContext, "companyId">) { return exposed(() => application(db, actor as WorkContext).mentionPeople(actor)); }
export function textSuggestions(db: SqlDatabase, actor: WorkContext, trigger: string, q: string, cookie?: string | null) { return exposed(() => application(db, actor, cookie).textSuggestions(actor, trigger, q, cookie ?? null)); }
export function validateMentions(db: SqlDatabase, actor: WorkContext, body: string, input: Mention[] = [], cookie?: string | null) { return exposed(() => application(db, actor, cookie).validateMentions(actor, body, input, cookie ?? null)); }
export function textStatements(db: SqlDatabase, actor: WorkContext, postId: string, ownerType: "post" | "comment", ownerId: string, body: string, mentions: Mention[]) { return exposed(() => application(db, actor).textStatements(actor, postId, ownerType, ownerId, body, mentions)); }
