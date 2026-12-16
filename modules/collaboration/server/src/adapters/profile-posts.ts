import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {socialPostScope} from '@erpx/collaboration-server/public/social-source-policy';
import {socialScopeKind} from '@erpx/collaboration-server/domain/social-source';
import {nativeOwnerReadAll} from './native-owner-read';
export async function memberProfilePostIds(write:SqlDatabase,actor:WorkContext,userId:string,before?:number,beforeId?:string){const postScope=await socialPostScope(actor),kind=`profile_posts_${socialScopeKind(actor)}${actor.assignmentId?'_assignment':''}`;
    return (await nativeOwnerReadAll<{id:string}>(write,actor.companyId,kind,[userId,...postScope.bindings,before??null,before??null,before??null,beforeId??null,beforeId??null])).results;
}
