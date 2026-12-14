import {existsSync,readFileSync} from 'node:fs';
import {createServer} from 'node:http';
import {resolve} from 'node:path';
import {afterEach,describe,expect,test,vi} from 'vitest';
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {createSocialSourceApplication,type SocialSourceRepository} from "@erpx/collaboration-server/application/social-source";
import {createSocialTextApplication,type SocialTextRepository} from "@erpx/collaboration-server/application/social-text";
import {createStaffNotificationApplication,type StaffNotificationPorts} from "@erpx/collaboration-server/application/staff-notifications";
// Lane 247 de-exported the application Ports types (their only consumers
// were these tests); derived locally from the factory signatures.
type SocialSourcePorts<T> = Parameters<typeof createSocialSourceApplication<T>>[0];
type SocialTextPorts<T> = Parameters<typeof createSocialTextApplication<T>>[0];
type SocialHomePorts<T> = Parameters<typeof createSocialHomeApplication<T>>[0];
type SocialAiPorts<T> = Parameters<typeof createSocialAiApplication<T>>[0];
type InboxPorts<T> = Parameters<typeof createInboxApplication<T>>[0];
type MessagingPorts<T> = Parameters<typeof createMessagingApplication<T>>[0];
type SocialTaskPorts<T> = Parameters<typeof createSocialTaskApplication<T>>[0];
type SocialAgentPorts<T> = Parameters<typeof createSocialAgentApplication<T>>[0];
type CurrentPushSessionCleanupPorts = Parameters<typeof createCurrentPushSessionCleanup>[0];
type WebPushPorts = Parameters<typeof createWebPushApplication>[0];
import {notificationChunkedRead,type NotificationScope} from "../../../modules/collaboration/server/src/adapters/notification-chunks";
import type {PostRow} from "@erpx/collaboration-server/domain/social-source";
import type {Mention} from "@erpx/collaboration-server/domain/social-text";
import type {StaffNotification} from "@erpx/collaboration-server/domain/staff-notifications";
const actor:WorkContext={userId:'owner',name:'Owner',email:'owner@example.test',assignmentId:'assignment',role:'holding_owner',companyId:'company',branchId:null,departmentId:null,holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',scope:{kind:'holding',holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',companyId:'company'},assignmentScope:'holding',inherited:false,modules:['collaboration'],assignments:[],workspaces:[]};
function repository<R extends object>(facts:Partial<R>,calls:string[]):R{return new Proxy(facts,{get(target,key){if(key==='then')return undefined;if(key in target)return target[key as keyof R];if(typeof key==='string'&&/^(prepare|guard)/.test(key))return (...args:unknown[])=>{calls.push(key+':'+JSON.stringify(args));return key;};return ()=>{throw Error('Unexpected fact '+String(key));};}})as R;}
const post:PostRow={id:'post',kind:'team',company_id:'company',branch_id:null,department_id:null,author_id:'owner',author_name:'Owner',body:'Reviewed source',mentions_json:'[]',content_json:null,rich_content_json:null,audience_kind:'company',audience_id:null,purpose:'update',edited_at:null,retracted_at:null,version:3,state:'published',linked_module:null,created_at:1};
function sources(facts:Partial<SocialSourceRepository<string>>={}){const calls:string[]=[],ports:SocialSourcePorts<string>={repository:repository<SocialSourceRepository<string>>({publishedPost:async()=>({...post}),selectedComments:async()=>({results:[]}),...facts},calls),clock:{now:()=>42},sha256:async(value)=>{calls.push('hash:'+value);return 'digest';}};return {calls,ports,app:createSocialSourceApplication(ports)};}
function text(facts:Partial<SocialTextRepository<string>>={}){const calls:string[]=[],ports:SocialTextPorts<string>={repository:repository<SocialTextRepository<string>>({activeMentionAccounts:async()=>({results:[{user_id:'member'}]}),assistantName:async()=>({home_ai_name:'Helper'}),currentAssistantName:async()=>({home_ai_name:'Helper'}),previousAssistantName:async()=>null,...facts},calls),clock:{now:()=>42},identifiers:{next:()=> 'notice'},mentionPrincipals:async()=>[{user_id:'member',display_name:'Member'}],getRecord:async()=>{throw Error('Unexpected record lookup');},searchReferences:async()=>[],captureJobAuthority:async(a)=>{calls.push('capture-authority');return a;}};return {calls,ports,app:createSocialTextApplication(ports)};}
const notice:Omit<StaffNotification,'href'>={id:'notice',record_type:'post',record_id:'post',record_version:1,message:'Review source',created_at:1,read_at:null};
function notifications(facts:Partial<StaffNotificationPorts>={}){const calls:string[]=[],ports=repository<StaffNotificationPorts>({repository:{notificationRows:async()=>({results:[notice]}),activityLead:async()=>null},readablePost:async(a)=>{calls.push('page:'+String((a as WorkContext).pageRequest));return {...post};},nativeFieldNotificationTarget:async()=>undefined,...facts},calls);return {calls,ports,app:createStaffNotificationApplication(ports)};}
describe('Authorized social sources use facts and injected time',()=>{
 test('missing or no longer readable published sources remain unavailable',async()=>{const f=sources({publishedPost:async()=>null});await expect(f.app.readablePost(actor,'post')).rejects.toMatchObject({code:'POST_NOT_FOUND',status:404});});
 test('linked business posts cannot become standalone source snapshots',async()=>{const f=sources({publishedPost:async()=>({...post,linked_module:'finance'})});await expect(f.app.sourceSnapshot(actor,'post',[])).rejects.toMatchObject({code:'SOURCE_UNSUPPORTED'});});
 test('deduplicates and sorts selected current comments before hashing the immutable evidence',async()=>{const f=sources({selectedComments:async(_id,ids)=>{expect(ids).toEqual(['a','b']);return {results:ids.map(id=>({id,body:'Comment '+id,author_name:'Member',version:2}))};}});expect(await f.app.sourceSnapshot(actor,'post',['b','a','a'])).toMatchObject({commentIds:['a','b'],hash:'digest'});expect(f.calls[0]).toContain('"version":3');});
 test('missing selected comments reject the snapshot rather than silently dropping evidence',async()=>{const f=sources();await expect(f.app.sourceSnapshot(actor,'post',['missing'])).rejects.toMatchObject({code:'SOURCE_CHANGED'});expect(f.calls).toEqual([]);});
 test('caps selected sources and UTF-8 bytes before provider hashing',async()=>{const f=sources();await expect(f.app.sourceSnapshot(actor,'post',Array.from({length:21},(_,i)=>String(i)))).rejects.toMatchObject({code:'SOURCE_LIMIT'});const large=sources({publishedPost:async()=>({...post,body:'ก'.repeat(7000)})});await expect(large.app.sourceSnapshot(actor,'post',[])).rejects.toMatchObject({code:'SOURCE_LIMIT'});expect(large.calls).toEqual([]);});
 test('same snapshot guard stages current source version and both clock fences',()=>{const f=sources();expect(f.app.sourceGuard('key',post,'member','step')).toBe('guardPublishedSource');expect(f.calls[0]).toBe('guardPublishedSource:["key","step","post","company",3,"member",42,42]');});
});
describe('Mentions, hashtags and assistant authority',()=>{
 test('stale spans and overlaps never resolve or stage changed mentions',async()=>{const f=text();await expect(f.app.validateMentions(actor,'@Member',[{kind:'person',targetId:'member',label:'Member',start:1,end:7}])).rejects.toMatchObject({code:'MENTION_CHANGED'});});
 test('active mentions must retain their current display name',async()=>{const f=text();await expect(f.app.validateMentions(actor,'@Renamed',[{kind:'person',targetId:'member',label:'Renamed',start:0,end:8}])).rejects.toMatchObject({code:'MENTION_RENAMED'});});
 test('a removed account cannot be mentioned',async()=>{const f=text();f.ports.mentionPrincipals=async()=>[];await expect(f.app.validateMentions(actor,'@Member',[{kind:'person',targetId:'member',label:'Member',start:0,end:7}])).rejects.toMatchObject({code:'MENTION_UNAVAILABLE'});});
 test('an assistant historical display name remains valid only when owner facts retain it',async()=>{const mention:Mention={kind:'agent',targetId:'erpx-assistant',label:'Old helper',start:0,end:11};const f=text({previousAssistantName:async()=>({})});expect(await f.app.validateMentions(actor,'@Old helper',[mention])).toEqual([mention]);await expect(text().app.validateMentions(actor,'@Old helper',[mention])).rejects.toMatchObject({code:'MENTION_UNAVAILABLE'});});
 test('assistant jobs capture current delegated authority before any durable effect',async()=>{const f=text();await f.app.textStatements(actor,'post','post','post','@Helper',[{kind:'agent',targetId:'erpx-assistant',label:'Helper',start:0,end:7}]);expect(f.calls[0]).toBe('capture-authority');expect(f.calls.some(c=>c.startsWith('prepareAssistantReply'))).toBe(true);});
 test('deduplicates mentioned targets and normalized hashtag bindings',async()=>{const f=text(),mention:Mention={kind:'person',targetId:'member',label:'Member',start:0,end:7};await f.app.textStatements(actor,'post','post','post','@Member #Topic #topic',[mention,mention]);expect(f.calls.filter(c=>c.startsWith('prepareMention:'))).toHaveLength(1);expect(f.calls.filter(c=>c.startsWith('prepareMentionNotice:'))).toHaveLength(1);expect(f.calls.filter(c=>c.startsWith('prepareTopic:'))).toHaveLength(1);});
 test('own mentions do not create a self notification',async()=>{const f=text();await f.app.textStatements(actor,'post','post','post','@Owner',[{kind:'person',targetId:'owner',label:'Owner',start:0,end:6}]);expect(f.calls.some(c=>c.startsWith('prepareMentionNotice'))).toBe(false);});
});
describe('native-social-text fam20 source guard',()=>{
 test('adapter carries no fragment fetch or literal AND glue',()=>{
  const source=readFileSync(resolve(process.cwd(),'modules/collaboration/server/src/adapters/native-social-text.ts'),'utf8');
  expect(source).not.toContain('nativeInboxSqlFragment(');
  expect(source).not.toContain("' AND '");
 });
});
describe('Notification projections recheck current source authorization',()=>{
 test('known producer types have resolvers and unknown events stay hidden',async()=>{const f=notifications();expect(f.app.hasStaffNotificationResolver('project_handoff')).toBe(true);expect(f.app.hasStaffNotificationResolver('unknown')).toBe(false);expect(await f.app.visibleNotifications(actor,[{...notice,record_type:'unknown'}])).toEqual([]);});
 test('rechecks source access with page memoization cleared and current source version',async()=>{const f=notifications();expect(await f.app.listStaffNotifications(actor)).toMatchObject([{href:'/posts/post',source:{kind:'post',version:3}}]);expect(f.calls).toEqual(['page:undefined']);});
 test('403 and 404 source withdrawal hides a notice without aborting the complete inbox',async()=>{for(const status of [403,404]){const f=notifications({readablePost:async()=>{throw new BusinessRuleError(status,'WITHDRAWN','Withdrawn');}});expect(await f.app.visibleNotifications(actor,[notice])).toEqual([]);}});
 test('unexpected authentication or persistence failures remain failures',async()=>{const f=notifications({readablePost:async()=>{throw new BusinessRuleError(401,'LOGIN_REQUIRED','Sign in');}});await expect(f.app.visibleNotifications(actor,[notice])).rejects.toMatchObject({status:401});});
});

import {createSocialHomeApplication,type SocialHomeRepository} from "@erpx/collaboration-server/application/social-home";
import {audienceScope,selectedAudience,type PostDraft,postDraftSchema} from "@erpx/collaboration-server/domain/social-home";
import {createSocialAiApplication,type SocialAiRepository} from "@erpx/collaboration-server/application/social-ai";
import {createMessagingFileApplication,type MessagingFilePorts} from "@erpx/collaboration-server/application/messaging-files";
import {createInboxApplication,type InboxRepository} from "@erpx/collaboration-server/application/inbox";
import type {Candidate} from "@erpx/collaboration-server/domain/inbox";
import {pushOriginAllowed,quietDelayMs,validatePushSubscription,preferenceInput} from "@erpx/collaboration-server/domain/web-push";
const draft:PostDraft={id:'draft',author_id:actor.userId,company_id:actor.companyId,branch_id:null,audience_kind:'company',audience_id:null,participants_json:'[]',sources_json:'[]',purpose:'update',body:'Draft text',department_id:null,version:1,published_post_id:null,mentions_json:'[]',content_json:null,rich_content_json:null,comment_parent_post_id:null,published_comment_id:null,cancelled_at:null,edit_post_id:null,edit_post_version:null,edit_saved_version:null};
function home(facts:Partial<SocialHomeRepository<string>>={}){const calls:string[]=[],ports=repository<SocialHomePorts<string>>({repository:repository<SocialHomeRepository<string>>({draft:async()=>({...draft}),commentDraftExists:async()=>null,richDraftExists:async()=>null,publishDraft:async()=>({...draft}),...facts},calls),clock:{now:()=>42},identifiers:{next:()=> 'id'},readablePost:async()=>({...post}),sourceGuard:()=> 'source',validateMentions:async()=>[],commands:{async replay<Result>():Promise<Result|null>{calls.push('replay');return null;},async commit<Result>(_actor:Pick<WorkContext,"userId"|"assignmentId"|"role"|"companyId"|"branchId"|"departmentId"|"iam"|"authority">,_key:string,operation:string,_input:unknown,_id:string,_version:number,result:Result,effects:string[]){calls.push('commit:'+operation+':'+effects.join(','));return result;}}},calls);return {calls,ports,app:createSocialHomeApplication<string>(ports)};}
const aiResult={summary:'Reviewed source',title:null,description:null,assigneeUserId:null,reviewerUserId:null,dueAt:null,missing:[],citations:['post']};
function ai(facts:Partial<SocialAiRepository<string>>={}){const calls:string[]=[],ports=repository<SocialAiPorts<string>>({repository:repository<SocialAiRepository<string>>({priorDraft:async()=>null,reserveUsage:async()=> 'reserve-usage',clearReserveAssertions:async()=> 'clear-reserve',finishDraft:async()=> 'finish-draft',finishUsage:async()=> 'finish-usage',clearFinishAssertions:async()=> 'clear-finish',captureActor:async()=> 'capture-actor',failDraft:async()=> 'fail-draft',failUsage:async()=> 'fail-usage',...facts},calls),clock:{now:()=>42},identifiers:{next:()=> 'draft'},sha256:async()=> 'hash',batch:async(effects)=>{calls.push('batch:'+effects.join(','));},sourceSnapshot:async()=>({post:{...post},sources:[{id:'post',version:3,body:post.body,author:'Owner'}],hash:'hash',commentIds:[]}),sourceGuard:()=> 'source',readablePost:async()=>({...post}),staffPeople:async()=>[],workContextGuards:()=>['authority'],aiRequestQuotaLock:()=> 'quota-lock'},calls);ports.writePhase=async(_actor,_phase,prepare)=>ports.batch(await prepare());return {calls,ports,app:createSocialAiApplication<string>(ports)};}
describe('Complete social draft and editing application boundary',()=>{
 test('company and branch publication remains constrained by the selected work assignment',()=>{expect(()=>audienceScope({...actor,assignmentScope:'branch',branchId:'branch'},{kind:'company'})).toThrowError(BusinessRuleError);expect(()=>audienceScope({...actor,assignmentScope:'branch',branchId:'branch'},{kind:'branch',id:'another'})).toThrowError(BusinessRuleError);});
 test('legacy branch choice retains department scope and rejects a different branch',()=>{const a={...actor,assignmentScope:'department' as const,branchId:'branch',departmentId:'department'};expect(selectedAudience(a,postDraftSchema.parse({body:'Text',branchId:'branch'}))).toEqual({kind:'department',id:'department'});expect(()=>selectedAudience(a,postDraftSchema.parse({body:'Text',branchId:'another'}))).toThrowError(BusinessRuleError);});
 test('selected people are deduplicated and cannot consist only of the author',()=>{expect(audienceScope(actor,{kind:'participants',userIds:['member','owner','member']})).toMatchObject({participants:['member']});expect(()=>audienceScope(actor,{kind:'participants',userIds:['owner']})).toThrowError(BusinessRuleError);});
 test('a mismatched rich document or ordered text cannot stage a draft',async()=>{const f=home();await expect(f.app.savePostDraft(actor,null,{body:'Changed',content:[{type:'text',text:'Original'}],expectedVersion:1},'key')).rejects.toMatchObject({code:'POST_CONTENT_CHANGED'});expect(f.calls).toEqual([]);});
 test('duplicate linked business sources are rejected before any owner read or mutation',async()=>{const f=home();await expect(f.app.savePostDraft(actor,null,{body:'Text',sources:[{kind:'staff_task',id:'task'},{kind:'staff_task',id:'task'}],expectedVersion:1},'key')).rejects.toMatchObject({code:'SOURCE_DUPLICATE'});expect(f.calls).toEqual([]);});
 test('published source still needs an explicit audience and complete image uploads',async()=>{let f=home({publishDraft:async()=>({...draft,audience_kind:null})});await expect(f.app.publishPost(actor,'draft',1,'key')).rejects.toMatchObject({code:'AUDIENCE_REQUIRED'});f=home({publishDraft:async()=>({...draft,content_json:JSON.stringify([{type:'text',text:'Draft text'},{type:'image',slotId:'slot',attachmentId:null,name:'pending.png'}])})});await expect(f.app.publishPost(actor,'draft',1,'key')).rejects.toMatchObject({code:'POST_IMAGE_PENDING'});expect(f.calls).toEqual([]);});
 test('receipt replay still rechecks currently readable source access',async()=>{const f=home();f.ports.commands.replay=async<Result>()=>{f.calls.push('replay');return {id:'post'} as Result;};f.ports.readablePost=async()=>{throw new BusinessRuleError(404,'POST_NOT_FOUND','Source removed');};await expect(f.app.postAction(actor,'post',{action:'appreciate',active:true},'key')).rejects.toMatchObject({code:'POST_NOT_FOUND'});expect(f.calls).toEqual(['replay']);});
 test('another author cannot edit and a stale author version cannot stage a revision',async()=>{let f=home();f.ports.readablePost=async()=>({...post,author_id:'other'});await expect(f.app.postAction(actor,'post',{action:'edit',body:'Changed',expectedVersion:3},'key')).rejects.toMatchObject({code:'POST_AUTHOR_REQUIRED'});f=home();await expect(f.app.postAction(actor,'post',{action:'edit',body:'Changed',expectedVersion:2},'key')).rejects.toMatchObject({code:'POST_CHANGED'});expect(f.calls).toEqual(['replay']);});
});
describe('Social provider reservations and authoritative completion',()=>{
 test('reservation commits before the provider and completion uses the same source guard',async()=>{const f=ai();const result=await f.app.createAiDraft(actor,'post',{kind:'summary',commentIds:[]},{},async()=>{expect(f.calls.at(-1)).toMatch(/^batch:authority,source,quota-lock,guardQuota,/);f.calls.push('provider');return {result:aiResult,inputTokens:3,outputTokens:2};});expect(result).toMatchObject({id:'draft',sourceVersion:3,sourceHash:'hash'});expect(f.calls.at(-1)).toBe('batch:authority,source,finish-draft,finish-usage,clear-finish');});
 test('fabricated citations never produce a ready draft and preserve failed usage accounting',async()=>{const f=ai();await expect(f.app.createAiDraft(actor,'post',{kind:'summary',commentIds:[]},{},async()=>({result:{...aiResult,citations:['invented']},inputTokens:1,outputTokens:1}))).rejects.toMatchObject({code:'AI_UNAVAILABLE'});expect(f.calls.at(-1)).toBe('batch:fail-draft,fail-usage');expect(f.calls).not.toContain('batch:authority,source,finish-draft,finish-usage,clear-finish');});
 test('source changes during provider work reject completion',async()=>{const f=ai();await expect(f.app.createAiDraft(actor,'post',{kind:'summary',commentIds:[]},{},async()=>{f.ports.sourceSnapshot=async()=>({post:{...post},sources:[],hash:'changed',commentIds:[]});return {result:aiResult,inputTokens:1,outputTokens:1};})).rejects.toMatchObject({code:'AI_UNAVAILABLE'});expect(f.calls.at(-1)).toBe('batch:fail-draft,fail-usage');});
 test('failed reservation prevents the provider from being called',async()=>{const f=ai();f.ports.batch=async()=>{throw Error('Quota guard failed');};let calls=0;await expect(f.app.createAiDraft(actor,'post',{kind:'summary',commentIds:[]},{},async()=>{calls++;return {result:aiResult,inputTokens:0,outputTokens:0};})).rejects.toMatchObject({code:'AI_LIMIT'});expect(calls).toBe(0);});
});
describe('Push policies remain independent of the machine clock and configuration',()=>{
 test('quiet hours spanning midnight use the explicit Thai local time and exact boundary',()=>{expect(quietDelayMs(Date.parse('2026-10-01T16:15:30.250Z'),22*60,7*60)).toBe((7*60+45)*60_000-30_250);expect(quietDelayMs(Date.parse('2026-10-02T00:00:00Z'),22*60,7*60)).toBe(0);});
 test('unknown and credential-bearing delivery endpoints are never accepted',()=>{const keys={p256dh:Buffer.alloc(65).toString('base64url'),auth:Buffer.alloc(16).toString('base64url')};expect(()=>validatePushSubscription({endpoint:'https://unrelated.example/path',keys})).toThrowError(BusinessRuleError);expect(()=>validatePushSubscription({endpoint:'https://user:password@fcm.googleapis.com/path',keys})).toThrowError(BusinessRuleError);});
 test('development loopback exceptions are conditional and forbidden ports stay excluded',()=>{expect(pushOriginAllowed('http://127.0.0.1:3100',[],false)).toBe(true);expect(pushOriginAllowed('http://127.0.0.1:3000',[],false)).toBe(false);expect(pushOriginAllowed('http://127.0.0.1:3100',[],true)).toBe(false);});
 test('one-sided and equal quiet windows reject before persistence',()=>{const base={work:true,mention:true,system:true,calendar:false,notice:false};expect(preferenceInput.safeParse({...base,quietStartMinute:5,quietEndMinute:null}).success).toBe(false);expect(preferenceInput.safeParse({...base,quietStartMinute:5,quietEndMinute:5}).success).toBe(false);});
});
const candidate:Candidate={id:'delivery',event_id:'event',company_id:'company',user_id:'owner',delivered_at:1,read_at:null,archived_at:null,source_type:'post',source_id:'post',source_version:3,category:'mention',preview:'Private source'};
function inbox(facts:Partial<InboxRepository>={}){const calls:string[]=[],ports=repository<InboxPorts<string>>({repository:repository<InboxRepository>({candidate:async()=>({...candidate}),...facts},calls),clock:{now:()=>42},identifiers:{next:()=> 'id'},candidates:async()=>({results:[candidate]}),visibleNotifications:async()=>[]},calls);return {calls,ports,app:createInboxApplication<string>(ports)};}
describe('Inbox read and mutation share current source privacy',()=>{
 test('unavailable sources are removed from the page; summary is native-only',async()=>{const f=inbox();expect((await f.app.inboxPage(actor,{})).items).toEqual([]);expect('inboxSummary' in f.app).toBe(false);});
 test('withdrawn source cannot mark even a previously delivered event as read',async()=>{const f=inbox();await expect(f.app.changeInboxState(actor,'delivery',{read:true})).rejects.toMatchObject({code:'INBOX_ITEM_NOT_FOUND'});expect(f.calls).toEqual([]);});
 test('malformed cursor is rejected before any projection lookup',async()=>{const f=inbox();await expect(f.app.inboxPage(actor,{cursor:'not-a-cursor'})).rejects.toMatchObject({code:'INVALID_CURSOR'});expect(f.calls).toEqual([]);});
});
function messageFile(){const calls:string[]=[],reader=new ReadableStream<Uint8Array>({start(controller){controller.enqueue(new Uint8Array([1]));controller.close();}}).getReader(),ports=repository<MessagingFilePorts<string>>({owned:undefined,clock:{now:()=>42},room:async()=>({version:3}),readOnly:()=>false,contentLength:()=>0,openInput:()=>reader,validSignature:()=>true,sha256:async()=> 'hash',commands:{async replay<Result>():Promise<Result|null>{return null;},async commit<Result>(_actor:WorkContext,_key:string,_op:string,_input:unknown,_id:string,_version:number,result:Result){return result;}},files:repository<MessagingFilePorts<string>['files']>({createSet:async()=>{calls.push('set');return {id:'set'};}},calls)},calls);return {calls,ports,app:createMessagingFileApplication<string>(ports)};}
describe('Private message intake guards precede owner file creation',()=>{
 test('rollback intake switch rejects before reading or creating files',async()=>{const f=messageFile();f.ports.readOnly=()=>true;await expect(f.app.uploadMessagingFile(actor,'room',{id:'10000000-0000-4000-8000-000000000001',name:'image.png',type:'image/png'})).rejects.toMatchObject({code:'ATTACHMENTS_READ_ONLY'});expect(f.calls).toEqual([]);});
 test('declared oversized inputs reject before opening the stream',async()=>{const f=messageFile();f.ports.contentLength=()=>10*1024*1024+1;f.ports.openInput=()=>{throw Error('Unexpected input read');};await expect(f.app.uploadMessagingFile(actor,'room',{id:'10000000-0000-4000-8000-000000000001',name:'image.png',type:'image/png'})).rejects.toMatchObject({code:'FILE_SIZE'});expect(f.calls).toEqual([]);});
 test('invalid content signatures cannot create quarantine sources',async()=>{const f=messageFile();f.ports.validSignature=()=>false;await expect(f.app.uploadMessagingFile(actor,'room',{id:'10000000-0000-4000-8000-000000000001',name:'image.png',type:'image/png'})).rejects.toMatchObject({code:'FILE_TYPE'});expect(f.calls).toEqual([]);});
 test('lost response replay returns the original receipt before creating any new file set',async()=>{const f=messageFile();f.ports.commands.replay=async<Result>()=>({id:'original'} as Result);expect(await f.app.uploadMessagingFile(actor,'room',{id:'10000000-0000-4000-8000-000000000001',name:'image.png',type:'image/png'})).toEqual({id:'original'});expect(f.calls).toEqual([]);});
});

import {createSocialTaskApplication} from "@erpx/collaboration-server/application/social-task";
import {createSocialAgentApplication} from "@erpx/collaboration-server/application/social-agent";
import {createCurrentPushSessionCleanup,createWebPushApplication} from "@erpx/collaboration-server/application/web-push";
import {createMessagingApplication,type MessagingRepository} from "@erpx/collaboration-server/application/messaging";
const emptyCalls:string[]=[];
function linkedTask(){const calls:string[]=[],ports:SocialTaskPorts<string>={clock:{now:()=>42},repository:{taskOrigin:async()=>null,aiProvider:async()=>null,guardAiDraft:()=> 'draft',bindTaskOrigin:async()=> 'origin'},sources:{read:async()=>({...post}),snapshot:async()=>({post:{...post},hash:'digest'}),guard:(_key,_post,user)=>{calls.push(user);return 'guard:'+user;}},providerGuard:()=> 'provider'};return {calls,ports,app:createSocialTaskApplication<string>(ports)};}
describe('Conversation to Operations task handoff',()=>{
 test('standalone tasks do not invent a conversation dependency',async()=>{const f=linkedTask();expect(await f.app.taskSourceStatements(actor,'key','task',[])).toEqual([]);});
 test('named conversation tasks cannot be attached to a project',async()=>{const f=linkedTask();f.ports.repository.taskOrigin=async()=>({post_id:'post'});await expect(f.app.taskSourceStatements(actor,'key','task',[],undefined,'project')).rejects.toMatchObject({code:'POST_TASK_PROJECT'});});
 test('changed source hash rejects origin binding',async()=>{const f=linkedTask();await expect(f.app.taskSourceStatements(actor,'key','task',[],{postId:'post',sourceVersion:3,sourceHash:'stale',commentIds:[],aiDraftId:null})).rejects.toMatchObject({code:'SOURCE_CHANGED'});expect(f.calls).toEqual([]);});
 test('every distinct participant must retain source access before the origin can be committed',async()=>{const f=linkedTask();const effects=await f.app.taskSourceStatements(actor,'key','task',['member','member'],{postId:'post',sourceVersion:3,sourceHash:'digest',commentIds:[],aiDraftId:null});expect(f.calls).toEqual(['owner','member']);expect(effects).toEqual(['guard:member','guard:owner','origin']);});
});
describe('Delegated assistant lease and explicit retry authority',()=>{
 test('missing requester-owned replies cannot be retried',async()=>{const ports=repository<SocialAgentPorts<string>>({repository:repository<SocialAgentPorts<string>['repository']>({requestReply:async()=>null},emptyCalls)},emptyCalls);await expect(createSocialAgentApplication<string>(ports).retryAgentReply(actor,'reply','key')).rejects.toMatchObject({code:'REPLY_UNAVAILABLE'});});
 test('an empty lease queue returns without calling any external provider',async()=>{const calls:string[]=[],ports=repository<SocialAgentPorts<string>>({repository:repository<SocialAgentPorts<string>['repository']>({expireLeases:async(now,second)=>{calls.push(`${now}:${second}`);},claimReply:async()=>null},calls),clock:{now:()=>42},identifiers:{next:()=> 'lease'}},calls);expect(await createSocialAgentApplication<string>(ports).drainSocialAgent({})).toBe(false);expect(calls).toEqual(['42:42']);});
});
describe('Push application configuration and endpoint ownership guards',()=>{
 test('disabled provider configuration returns available=false without touching user state',async()=>{const ports=repository<WebPushPorts>({configuration:()=>null},emptyCalls);expect(await createWebPushApplication(ports).pushSettings(actor)).toMatchObject({available:false,deviceCount:0});});
 test('an unapproved origin cannot touch subscriptions or validate its payload',async()=>{const ports=repository<WebPushPorts>({configuration:()=>({publicKey:'public',privateKey:'private',subject:'mailto:owner@example.test',dataKey:new Uint8Array(32)}),allowedOrigin:()=>false},emptyCalls);await expect(createWebPushApplication(ports).registerPush(actor,'https://unknown.example','/inbox',{})).rejects.toMatchObject({code:'PUSH_ORIGIN_FORBIDDEN'});});
});
function sessionCleanupFixture() {
 const calls:string[]=[];
 const ports:CurrentPushSessionCleanupPorts={
  session:vi.fn(async()=>{calls.push('session');return {userId:'current-user',sessionId:'current-session'};}),
  holdingId:vi.fn(async(slug)=>{calls.push('holding:'+slug);return 'h001';}),
  remove:vi.fn(async(holding,user,session)=>{calls.push(`remove:${holding}:${user}:${session}`);return {removed:true};}),
 };
 return {ports,calls,run:createCurrentPushSessionCleanup(ports)};
}
describe('Push cleanup authenticates its own session before selecting a business workspace',()=>{
 test.each([null,'https://unrelated.example'])('rejects origin %s before authentication or owner access',async origin=>{
  const f=sessionCleanupFixture();
  await expect(f.run({holdingSlug:'acme',origin,expectedOrigin:'https://console.example'})).rejects.toMatchObject({status:403,code:'ORIGIN_FORBIDDEN'});
  expect(f.calls).toEqual([]);
  expect(f.ports.session).not.toHaveBeenCalled();expect(f.ports.holdingId).not.toHaveBeenCalled();expect(f.ports.remove).not.toHaveBeenCalled();
 });
 test('a missing normal session returns 401 before Holding lookup or cleanup',async()=>{
  const f=sessionCleanupFixture();f.ports.session=vi.fn(async()=>null);
  await expect(f.run({holdingSlug:'acme',origin:'https://console.example',expectedOrigin:'https://console.example'})).rejects.toMatchObject({status:401,code:'UNAUTHENTICATED'});
  expect(f.ports.holdingId).not.toHaveBeenCalled();expect(f.ports.remove).not.toHaveBeenCalled();
 });
 test('unexpected authentication failures propagate without owner lookup or cleanup',async()=>{
  const f=sessionCleanupFixture(),failure=Error('authentication store unavailable');f.ports.session=vi.fn(async()=>{throw failure;});
  await expect(f.run({holdingSlug:'acme',origin:'https://console.example',expectedOrigin:'https://console.example'})).rejects.toBe(failure);
  expect(f.ports.holdingId).not.toHaveBeenCalled();expect(f.ports.remove).not.toHaveBeenCalled();
 });
 test('an unavailable Holding cannot invoke session cleanup',async()=>{
  const f=sessionCleanupFixture(),failure=Error('HOLDING_NOT_FOUND');f.ports.holdingId=vi.fn(async()=>{throw failure;});
  await expect(f.run({holdingSlug:'missing',origin:'https://console.example',expectedOrigin:'https://console.example'})).rejects.toBe(failure);
  expect(f.calls).toEqual(['session']);expect(f.ports.remove).not.toHaveBeenCalled();
 });
 test('uses only authenticated user and session IDs without Company selection',async()=>{
  const f=sessionCleanupFixture();
  await expect(f.run({holdingSlug:'acme',origin:'https://console.example',expectedOrigin:'https://console.example'})).resolves.toEqual({removed:true});
  expect(f.calls).toEqual(['session','holding:acme','remove:h001:current-user:current-session']);
  expect(f.ports.remove).toHaveBeenCalledExactlyOnceWith('h001','current-user','current-session');
 });
 test('does not turn a native cleanup failure into a successful response',async()=>{
  const f=sessionCleanupFixture(),failure=Error('subscription store unavailable');f.ports.remove=vi.fn(async()=>{throw failure;});
  await expect(f.run({holdingSlug:'acme',origin:'https://console.example',expectedOrigin:'https://console.example'})).rejects.toBe(failure);
 });
});
function messaging(facts:Partial<MessagingRepository<string>>={}){const calls:string[]=[],ports=repository<MessagingPorts<string>>({repository:repository<MessagingRepository<string>>({room:async()=>null,...facts},calls)},calls);return {calls,ports,app:createMessagingApplication<string>(ports)};}
describe('Message command source and recipient boundaries',()=>{
 test('a direct conversation requires exactly one other person before any owner read',async()=>{const f=messaging();await expect(f.app.createMessagingRoom(actor,{kind:'direct',name:'',members:['owner']},'key')).rejects.toMatchObject({code:'RECIPIENT_REQUIRED'});expect(f.calls).toEqual([]);});
 test('withdrawn room access rejects a send before checking command replay',async()=>{const f=messaging();await expect(f.app.sendMessagingMessage(actor,'room',{body:'Text',files:[]},'key')).rejects.toMatchObject({code:'CHAT_NOT_FOUND'});expect(f.calls).toEqual([]);});
});

describe('Social AI owner phase callbacks',()=>{
 test('prepares each reservation and completion inside the supplied owner phase with provider IO between phases',async()=>{const f=ai(),phases:string[]=[];f.ports.writePhase=async(a,phase,prepare)=>{expect(a).toBe(actor);phases.push(phase.phase);expect(phase).toMatchObject({postId:'post',reservationId:'draft',sourceHash:'hash'});await f.ports.batch(await prepare());};await f.app.createAiDraft(actor,'post',{kind:'summary',commentIds:[]},{},async()=>{expect(phases).toEqual(['reserve']);return {result:aiResult,inputTokens:1,outputTokens:1};});expect(phases).toEqual(['reserve','finish']);});
 test('a refused final owner phase invokes only original failure cleanup after the provider has been billed',async()=>{const f=ai(),phases:string[]=[];f.ports.writePhase=async(_a,phase,prepare)=>{phases.push(phase.phase);if(phase.phase==='finish')throw new BusinessRuleError(403,'CURRENT_AUTHORITY_CHANGED','Original authority changed');return f.ports.batch(await prepare());};await expect(f.app.createAiDraft(actor,'post',{kind:'summary',commentIds:[]},{},async()=>({result:aiResult,inputTokens:1,outputTokens:1}))).rejects.toMatchObject({code:'AI_UNAVAILABLE'});expect(phases).toEqual(['reserve','finish','failure']);expect(f.calls.at(-1)).toBe('batch:fail-draft,fail-usage');});
});

import {createMessagingCommands,validMessagingReceipt,validMessagingUpload} from '@erpx/collaboration-ui/lib/messaging-command';
import {createElement} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {MessagingInbox} from '@erpx/collaboration-ui/components/messaging/inbox';
vi.mock("@erpx/platform-shared-ui/lib/destination-router",()=>({useRouter:()=>({push:vi.fn()})}));
vi.mock('next/navigation',()=>({usePathname:()=>'/holdings/test/inbox/messages',useSearchParams:()=>new URLSearchParams(),useRouter:()=>({push:vi.fn(),replace:vi.fn()})}));
describe('Messages captured command and initial owner content',()=>{
 test('does not acknowledge another message and retries the exact original body/key before a newer draft',async()=>{
  const calls:RequestInit[]=[],commands=createMessagingCommands(async(_url,init)=>{calls.push(init!);return Response.json({data:{id:calls.length===1?'message-other':'message-key'}});},()=> 'key'),attempt=commands.prepare('rooms/room/messages',{body:'Original retained text',files:[]},'account');
  await expect(commands.execute('/messages',attempt,'account')).rejects.toThrow(/acknowledgement/);expect(commands.pending()).toEqual(attempt);expect(()=>commands.prepare('rooms/room/messages',{body:'Later local edit',files:[]},'account')).toThrow(/newer draft/);expect(await commands.execute('/messages',attempt,'account')).toEqual({id:'message-key'});expect(calls[0].body).toBe(calls[1].body);expect(new Headers(calls[0].headers).get('Idempotency-Key')).toBe(new Headers(calls[1].headers).get('Idempotency-Key'));expect(commands.pending()).toBeNull();
 });
 test('keeps a received result unresolved after the actual selected context changes during the request',async()=>{
  let context='original';const fetcher=vi.fn(async()=>{context='replacement';return Response.json({data:{id:'message-key'}});}),commands=createMessagingCommands(fetcher,()=> 'key'),attempt=commands.prepare('rooms/room/messages',{body:'Original',files:[]},context);
  await expect(commands.execute('/messages',attempt,()=>context)).rejects.toThrow(/context/);expect(commands.pending()).toEqual(attempt);await expect(commands.execute('/messages',attempt,()=>context)).rejects.toThrow(/original account/);expect(fetcher).toHaveBeenCalledTimes(1);
 });
 test('a first definitive original denial allows editing, while an uncertain failure retains its original action',async()=>{
  let index=0;const denied=createMessagingCommands(async()=>Response.json({error:{message:'Original current policy'}},{status:403}),()=>`key${++index}`),a=denied.prepare('rooms/room/messages',{body:'Denied',files:[]},'account');await expect(denied.execute('/messages',a,'account')).rejects.toThrow('Original current policy');expect(denied.pending()).toBeNull();expect(denied.prepare(a.path,{body:'Changed',files:[]},'account').key).toBe('key2');
  const unknown=createMessagingCommands(async()=>Response.json({error:{message:'Lost result'}},{status:503}),()=> 'key'),b=unknown.prepare('rooms/room/messages',{body:'Original',files:[]},'account');await expect(unknown.execute('/messages',b,'account')).rejects.toThrow('Lost result');expect(unknown.pending()).toEqual(b);
 });
 test('retains an uncertain upload before send without silently substituting selected files',()=>{
  const commands=createMessagingCommands(),attempt=commands.prepare('rooms/room/messages',{body:'Original',files:['first']},'account');commands.retain(attempt);expect(()=>commands.prepare(attempt.path,{body:'Original',files:['later']},'account')).toThrow(/newer draft/);expect(commands.pending()).toEqual(attempt);
 });
 test.each([
  ['rooms',{kind:'group'},{id:'room-key'},true],['rooms',{kind:'direct'},{id:`dm-${'a'.repeat(64)}`},true],['rooms',{kind:'direct'},{id:'foreign'},false],['teams',{}, {id:'team-key',roomId:'general-key'},true],['teams',{}, {id:'team-key'},false],['teams/team/channels',{}, {id:'channel-key'},true],['rooms/current',{}, {id:'other'},false],['files/file/discard',{}, {id:'file',state:'withdrawn'},true],['files/file/discard',{}, {id:'file',state:'draft'},false],
 ])('validates the actual %s owner receipt', (path,input,result,valid)=>{expect(validMessagingReceipt({path:String(path),body:JSON.stringify(input),key:'key',context:'account'},result)).toBe(valid);});
 test('accepts upload acknowledgement only for this exact fully scanned native file',()=>{
  const value={id:'native',attachmentLinkId:'attachment-link-real',sourceId:'attachment-real',state:'available'};expect(validMessagingUpload(value,'native')).toBe(true);expect(validMessagingUpload(value,'other')).toBe(false);expect(validMessagingUpload({...value,sourceId:undefined},'native')).toBe(false);expect(validMessagingUpload({...value,state:'quarantined'},'native')).toBe(false);
 });
 test('renders the supplied current conversations with draining controls in initial server content',()=>{
  const html=renderToStaticMarkup(createElement(MessagingInbox,{base:'/holdings/test',userId:'worker',contextToken:'opaque',initialTab:'chats',updates:null,initialOverview:{rooms:[],teams:[],purchase:{newWork:false,settleExisting:true,history:true,revision:'revision'}}}));expect(html).toContain('Messages is draining');expect(html).not.toContain('Loading conversations');expect(html).toMatch(/disabled=""[^>]*aria-label="New chat"|aria-label="New chat"[^>]*disabled=""/);expect(html).not.toContain('authority_json');
 });
 test('renders the exact selected original conversation and messages before hydration',()=>{
  const room={id:'room',name:'Original room',kind:'direct' as const,team_id:null,private:false,owner_id:'worker',version:1,last_seq:1,unread:0,preview:'Actual retained body',updated_at:1},html=renderToStaticMarkup(createElement(MessagingInbox,{base:'/holdings/test',userId:'worker',contextToken:'opaque',initialTab:'chats',initialRoom:'room',updates:null,initialOverview:{rooms:[room],teams:[]},initialHistory:{room,messages:[{id:'message',seq:1,sender_id:'worker',sender_name:'Worker',body:'Actual retained body',created_at:1,files:[]}],hasMore:false}}));expect(html).toContain('Actual retained body');expect(html).not.toContain('Loading conversations');expect(html).not.toContain('Loading messages');
 });
});

import {createSocialCommands,createSocialImageCommands,validSocialReceipt,validSocialImageReceipt,type SocialAttempt} from '@erpx/collaboration-ui/lib/social-command';
import {SocialHome} from '@erpx/collaboration-ui/components/social-home';
import {SocialCommandProvider,useSocialRenderedContext} from '@erpx/collaboration-ui/components/social-command-context';
import type {HomePost} from '@erpx/collaboration-server/public/social-home';
const socialUrl='/api/v1/holdings/test/posts/post';
function submittedSocial(url=socialUrl,input:unknown={action:'edit',expectedVersion:3,body:'Original'}):SocialAttempt{return {url,body:JSON.stringify(input),key:'key',context:'original'};}
describe('Social captured acknowledgement and current initial content',()=>{
 test('refuses another native post receipt and retains exactly the original body/key before newer edits',async()=>{
  const calls:RequestInit[]=[],commands=createSocialCommands(async(_url,init)=>{calls.push(init!);return Response.json({data:{id:calls.length===1?'other':'post',version:4}});},()=> 'key'),attempt=commands.prepare(socialUrl,{action:'edit',expectedVersion:3,body:'Original'},'original');
  await expect(commands.execute(attempt,()=> 'original')).rejects.toThrow(/acknowledgement/);expect(commands.pending()).toEqual(attempt);expect(()=>commands.prepare(socialUrl,{action:'edit',expectedVersion:3,body:'Later draft'},'original')).toThrow(/newer draft/);expect((await commands.execute(attempt,()=> 'original')).result).toEqual({id:'post',version:4});expect(calls[0].body).toBe(calls[1].body);expect(new Headers(calls[0].headers).get('Idempotency-Key')).toBe(new Headers(calls[1].headers).get('Idempotency-Key'));expect(commands.pending()).toBeNull();
 });
 test('does not consume a parsed receipt when selected account changes during transport',async()=>{let context='original';const send=vi.fn(async()=>{context='other';return Response.json({data:{id:'post',version:4}});}),commands=createSocialCommands(send,()=> 'key'),attempt=commands.prepare(socialUrl,{action:'edit',expectedVersion:3},context);await expect(commands.execute(attempt,()=>context)).rejects.toThrow(/account or role/);expect(commands.pending()).toEqual(attempt);await expect(commands.execute(attempt,()=>context)).rejects.toThrow(/original account/);expect(send).toHaveBeenCalledOnce();});
 test('a first confirmed current 403 permits review while a lost result retains its original request',async()=>{const denied=createSocialCommands(async()=>Response.json({error:{message:'Current source policy'}},{status:403}),()=> 'key'),a=denied.prepare(socialUrl,{action:'follow',active:true},'original');await expect(denied.execute(a,()=> 'original')).rejects.toThrow('Current source policy');expect(denied.pending()).toBeNull();const lost=createSocialCommands(async()=>{throw Error('Connection lost');},()=> 'key'),b=lost.prepare(socialUrl,{action:'follow',active:true},'original');await expect(lost.execute(b,()=> 'original')).rejects.toThrow('Connection lost');expect(lost.pending()).toEqual(b);});
 test('a later confirmed denial cannot erase an earlier uncertain original submission',async()=>{let n=0;const commands=createSocialCommands(async()=>Response.json({error:{message:++n===1?'Lost':'Original authority revoked'}},{status:n===1?503:403}),()=> 'key'),attempt=commands.prepare(socialUrl,{action:'retract'},'original');await expect(commands.execute(attempt,()=> 'original')).rejects.toThrow('Lost');await expect(commands.execute(attempt,()=> 'original')).rejects.toThrow('Original authority revoked');expect(commands.pending()).toEqual(attempt);});
 test.each([
  ['/beta/drafts',{expectedVersion:1},{id:'post-draft-key',version:1},true],['/beta/drafts/draft',{expectedVersion:3},{id:'draft',version:4},true],['/beta/drafts/draft',{expectedVersion:3},{id:'draft',version:3},false],['/beta/drafts/draft/publish',{expectedVersion:4},{id:'post-draft',version:1},true],['/beta/comment-uploads',{postId:'post'},{id:'comment-upload-key'},true],['/beta/post-edit-uploads',{postId:'post',expectedVersion:3},{id:'post-edit-upload-key',version:1},true],['/posts/post/task',{}, {id:'task-post-post',version:1,state:'draft'},true],['/posts/post/task',{}, {id:'task-post-other',version:1,state:'draft'},false],['/posts/post',{action:'edit_comment',commentId:'comment'},{id:'other',version:4},false],
 ])('validates the exact native %s receipt',async(path,input,result,valid)=>{expect(await validSocialReceipt(submittedSocial('/api/v1/holdings/test'+path,input),result)).toBe(valid);});
 test('requires exact private AI id, complete owner output and selected original comments',async()=>{const attempt=submittedSocial(socialUrl+'/ai-drafts',{kind:'summary',commentIds:['comment']}),bytes=await crypto.subtle.digest('SHA-256',new TextEncoder().encode('company:owner:key')),id=[...new Uint8Array(bytes)].map(value=>value.toString(16).padStart(2,'0')).join(''),value={id,sourceVersion:3,sourceHash:'source',commentIds:['comment'],result:aiResult};expect(await validSocialReceipt(attempt,value,{companyId:'company',userId:'owner'})).toBe(true);expect(await validSocialReceipt(attempt,{...value,result:{summary:'Malformed'}},{companyId:'company',userId:'owner'})).toBe(false);expect(await validSocialReceipt(attempt,{...value,commentIds:['unselected']},{companyId:'company',userId:'owner'})).toBe(false);expect(await validSocialReceipt(attempt,value,{companyId:'company',userId:'other'})).toBe(false);});
 test('an exact retry resumes the original paused multi-stage action without a second save or replacement upload reservation',async()=>{let calls=0;const commands=createSocialCommands(async()=>{calls++;if(calls===1)throw Error('Lost native upload reservation response');return Response.json({data:{uploadIntentId:'native',uploadUrl:'/api/v1/holdings/test/uploads/native/content',attachmentSetId:'set',attachmentLinkId:'link'}});},()=> 'original-key'),attempt=commands.prepare('/api/v1/holdings/test/uploads',{ownerType:'social_draft',ownerId:'original-draft',filename:'image.png'},'original'),stages=['draft-saved'];await expect(commands.execute(attempt,()=> 'original')).rejects.toThrow('Lost');const continued=commands.wait(attempt).then(reply=>{stages.push('original-upload-resumed');return reply;});expect(stages).toEqual(['draft-saved']);await commands.execute(attempt,()=> 'original');expect((await continued).result).toMatchObject({uploadIntentId:'native'});expect(stages).toEqual(['draft-saved','original-upload-resumed']);expect(calls).toBe(2);});
 test('accepts only the original clean compatibility-bound image and keeps owner revision private to the original draft',()=>{const url='/api/v1/holdings/test/uploads/native/content',receipt={id:'attachment-native',attachmentSetId:'set',attachmentLinkId:'link',state:'available',ownerVersion:4};expect(validSocialImageReceipt(url,receipt)).toBe(true);expect(validSocialImageReceipt(url,{...receipt,id:'attachment-other'})).toBe(false);expect(validSocialImageReceipt(url,{...receipt,state:'quarantined'})).toBe(false);expect(validSocialImageReceipt(url,{...receipt,ownerVersion:undefined})).toBe(false);});
 test('accepts a reservation only for the exact native local upload URL before any private image bytes leave the editor',async()=>{const attempt=submittedSocial('/api/v1/holdings/test/uploads',{ownerType:'social_draft',ownerId:'draft'}),receipt={uploadIntentId:'native',uploadUrl:'/api/v1/holdings/test/uploads/native/content',attachmentSetId:'set',attachmentLinkId:'link'};expect(await validSocialReceipt(attempt,receipt)).toBe(true);expect(await validSocialReceipt(attempt,{...receipt,uploadUrl:'https://other.invalid/upload'})).toBe(false);expect(await validSocialReceipt(attempt,{...receipt,uploadUrl:'/api/v1/holdings/test/uploads/other/content'})).toBe(false);});
 test('retries an uncertain image using the exact original File and reservation URL then resumes only its original stage',async()=>{const file=new File(['actual private image fixture'],'image.png',{type:'image/png'}),requests:Array<{url:RequestInfo|URL;init?:RequestInit;ack?:string}>=[],images=createSocialImageCommands(async(url,init,_completion,ack)=>{requests.push({url,init,ack});if(requests.length===1)throw Error('Unknown native byte result');return Response.json({data:{id:'attachment-native',attachmentSetId:'set',attachmentLinkId:'link',state:'available',ownerVersion:4}});}),attempt=images.prepare('/api/v1/holdings/test/uploads/native/content',file,'original');await expect(images.execute(attempt,()=> 'original','/api/v1/holdings/test')).rejects.toThrow('Unknown');const continued=images.wait();expect(()=>images.prepare(attempt.url,new File(['different'],'later.png'),'original')).toThrow(/original submitted image/);await images.execute(attempt,()=> 'original','/api/v1/holdings/test');expect(await continued).toMatchObject({id:'attachment-native',ownerVersion:4});expect(requests[0].url).toBe(requests[1].url);expect(requests[0].init?.body).toBe(file);expect(requests[1].init?.body).toBe(file);expect(requests.every(request=>request.ack==='caller')).toBe(true);expect(images.pending()).toBeNull();});
 test('rejects external image targets before any bytes and retains unknown current-context receipts for original review',async()=>{const file=new File(['private'],'image.png'),send=vi.fn(async()=>Response.json({data:{id:'attachment-native',attachmentSetId:'set',attachmentLinkId:'link',state:'available',ownerVersion:4}})),images=createSocialImageCommands(send);await expect(images.execute(images.prepare('https://other.invalid/api/v1/holdings/test/uploads/native/content',file,'original'),()=> 'original','/api/v1/holdings/test')).rejects.toThrow(/target is invalid/);expect(send).not.toHaveBeenCalled();let context='original';const late=createSocialImageCommands(async()=>{context='other';return Response.json({data:{id:'attachment-native',attachmentSetId:'set',attachmentLinkId:'link',state:'available',ownerVersion:4}});}),attempt=late.prepare('/api/v1/holdings/test/uploads/native/content',file,context);await expect(late.execute(attempt,()=>context,'/api/v1/holdings/test')).rejects.toThrow(/account changed/);expect(late.pending()).toEqual(attempt);});
 test('renders actual server posts with included draining controls and no private authority snapshot',()=>{
  const item:HomePost={...post,audience_name:null,audience_count:0,audienceLabel:'Company',aiName:'Assistant',content:null,richContent:null,mentions:[],linkedSources:[],comments:[],files:[],agentReplies:[],appreciationCount:0,appreciated:0,followed:0,commentCount:0,task:null,trackingState:null,hasTask:false,purchase:{newWork:false,settleExisting:true,history:true,revision:'opaque-purchase',createTask:false}},html=renderToStaticMarkup(createElement(SocialCommandProvider,{value:{apiRoot:'/api/v1/holdings/test',token:'opaque',companyId:'company',userId:'owner'}},createElement(SocialHome,{base:'/holdings/test',userId:'owner',name:'Owner',branchId:null,canModerate:false,initialPosts:[item],initialMeta:{people:[],branches:[],drafts:[],tasks:[]},single:true})));expect(html).toContain('Reviewed source');expect(html).not.toContain('Loading team updates');expect(html).not.toContain('authority_json');expect(html).toMatch(/disabled=""[^>]*aria-label="Thanks"|aria-label="Thanks"[^>]*disabled=""/);expect(html).toMatch(/disabled=""[^>]*aria-label="Create task"|aria-label="Create task"[^>]*disabled=""/);
 });
});


test('keeps the shared Social command context free of DOM and preserves each actual provider identity',()=>{
 const child=createElement('section',{className:'retained-staff-editor','data-width':'640'},'Existing staff editor'),expected=renderToStaticMarkup(child);
 let observed:ReturnType<typeof useSocialRenderedContext>;
 function Consumer(){observed=useSocialRenderedContext();return child;}
 expect(renderToStaticMarkup(createElement(Consumer))).toBe(expected);expect(observed!).toBeNull();
 for(const value of [{apiRoot:'/api/v1/holdings/first',token:'fictional-one',companyId:'company-one',userId:'user-one'},{apiRoot:'/api/v1/holdings/second',token:'fictional-two',companyId:'company-two',userId:'user-two'}]){
  expect(renderToStaticMarkup(createElement(SocialCommandProvider,{value},createElement(Consumer)))).toBe(expected);
  expect(observed!).toBe(value);
 }
});

// Execute the actual adapter exports and their projection functions with only
// the original visibility application and named owner destination read as ports.
// This is a projection/wiring test, not a native authorization assertion.
async function initialCountProjectionEntry(surface:'list'|'notifications'|'inbox',items:object[],destinations:(db:unknown,actor:WorkContext,ids:readonly string[])=>Promise<Record<string,string>>){
 const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),name=surface==='list'?'listStaffNotifications':surface==='notifications'?'notificationsPage':'inboxPage',helper=surface==='inbox'?'projectInitialCountInbox':'projectInitialCountNotifications',file=surface==='inbox'?'inbox':'staff-notifications',source=await readFile(new URL(`../../../modules/collaboration/server/src/adapters/${file}.ts`,import.meta.url),'utf8'),tree=ts.createSourceFile(file+'.ts',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TS),functions=tree.statements.filter((node):node is import('typescript').FunctionDeclaration=>ts.isFunctionDeclaration(node)&&[name,helper].includes(node.name?.text??''));
 expect(functions.some(node=>node.name?.text===name)).toBe(true);const code=ts.transpileModule(functions.map(node=>node.getText(tree)).join('\n'),{compilerOptions:{esModuleInterop: false, target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText,page={items,nextCursor:'retained-cursor',hasMore:true},application=()=>({listStaffNotifications:async()=>items,notificationsPage:async()=>page,inboxPage:async()=>page}),exposed=async(run:()=>Promise<unknown>)=>run();
 return new Function('exports','initialPhysicalStockCountDestinations','application','exposed',`${code}\nreturn ${name};`)({},destinations,application,exposed) as (db:unknown,actor:WorkContext,query?:object)=>Promise<unknown>;
}
test.each(['list','notifications','inbox'] as const)('projects current native initial Count destinations once at final %s boundary while preserving generic hrefs and immutable source identities',async surface=>{
 const inbox=surface==='inbox',db={owned:'holding-read'},initialId='count-native-verified',canonical='/customers-sales/sales/settings/initial-stock/'+encodeURIComponent(initialId),make=(id:string,kind:string)=>Object.freeze({id:'notice-'+id+'-'+kind,...(inbox?{sourceType:kind,sourceId:id}:{record_type:kind,record_id:id}),href:kind==='stock_count'?'/stock-counts/'+encodeURIComponent(id):'/posts/'+encodeURIComponent(id),source:Object.freeze({kind,id,href:kind==='stock_count'?'/stock-counts/'+encodeURIComponent(id):'/posts/'+encodeURIComponent(id),label:kind})}),items=[make(initialId,'stock_count'),make('ordinary-count','stock_count'),make(initialId,'post'),make(initialId,'stock_count')],original=JSON.stringify(items),resolve=vi.fn(async()=>({[initialId]:canonical})),entry=await initialCountProjectionEntry(surface,items,resolve),result=await entry(db,actor,{view:'all'}) as typeof items|{items:typeof items;nextCursor:string;hasMore:boolean},rows=Array.isArray(result)?result:result.items;
 expect(resolve).toHaveBeenCalledExactlyOnceWith(db,actor,[initialId,'ordinary-count']);expect(rows.map(item=>item.href)).toEqual([canonical,items[1].href,items[2].href,canonical]);expect(rows.map(item=>item.source.href)).toEqual(rows.map(item=>item.href));expect(rows[0].source).toMatchObject({kind:'stock_count',id:initialId});expect(rows[1]).toBe(items[1]);expect(rows[2]).toBe(items[2]);expect(JSON.stringify(items)).toBe(original);expect(Object.keys(rows[0]).sort()).toEqual(Object.keys(items[0]).sort());expect(Object.keys(rows[0].source).sort()).toEqual(Object.keys(items[0].source).sort());if(!Array.isArray(result))expect(result).toMatchObject({nextCursor:'retained-cursor',hasMore:true});
 resolve.mockClear();const noCount=[items[2]],ordinary=await initialCountProjectionEntry(surface,noCount,resolve),unchanged=await ordinary(db,actor,{}) as typeof noCount|{items:typeof noCount};expect(Array.isArray(unchanged)?unchanged:unchanged.items).toBe(noCount);expect(resolve).not.toHaveBeenCalled();
});
test('final Inbox projection propagates an unexpected named owner read failure instead of returning a misleading Supply destination',async()=>{
 const entry=await initialCountProjectionEntry('inbox',[{sourceType:'stock_count',sourceId:'count',href:'/stock-counts/count'}],async()=>{throw Error('Current native source read failed');});await expect(entry({},actor,{})).rejects.toThrow('Current native source read failed');
});


// UI acknowledgement identity must be checked against the original request,
// not merely accepted because another command returned a plausible receipt.
import { matchesCollaborationReceipt } from "@erpx/collaboration-ui/lib/collaboration-work-read-model";
describe("collaboration acknowledgement identity", () => {
  test("creation and retry require the original idempotency key", () => {
    const body = JSON.stringify({sourceType:"field_service_order",sourceId:"order"});
    expect(matchesCollaborationReceipt(body,"original",{id:"action-card-original",version:1,status:"open"})).toBe(true);
    expect(matchesCollaborationReceipt(body,"original",{id:"action-card-new",version:1,status:"open"})).toBe(false);
    expect(matchesCollaborationReceipt(body,"original",{id:"action-card-original",version:2,status:"open"})).toBe(false);
  });
  test("each transition binds its id, next version and exact status", () => {
    for (const [entity,action,status] of [["relation","remove","removed"],["card","complete","completed"],["card","cancel","cancelled"],["card","reassign","open"]]) {
      const body=JSON.stringify({entity,id:"original",action,expectedVersion:7});
      expect(matchesCollaborationReceipt(body,"retry",{id:"original",version:8,status})).toBe(true);
      expect(matchesCollaborationReceipt(body,"retry",{id:"other",version:8,status})).toBe(false);
      expect(matchesCollaborationReceipt(body,"retry",{id:"original",version:7,status})).toBe(false);
      expect(matchesCollaborationReceipt(body,"retry",{id:"original",version:8,status:"active"})).toBe(false);
    }
  });
  test("relation creation and malformed or overflowing attempts fail closed", () => {
    expect(matchesCollaborationReceipt('{"entity":"relation"}',"key",{id:"record-relation-key",version:1,status:"active"})).toBe(true);
    for (const body of ['null','[]','{','{"id":"a","expectedVersion":9007199254740991,"action":"complete"}','{"id":"a","expectedVersion":0,"action":"complete"}']) expect(matchesCollaborationReceipt(body,"key",{id:"a",version:1,status:"completed"})).toBe(false);
  });
});

describe('Native Field notification consumers',()=>{
 test.each(['operations','collaboration'] as const)('uses authorized native %s destinations without invoking the retired reader',async kind=>{
  const href=kind==='operations'?'/field-service/operations/exception':'/field-service/collaboration';
  const f=notifications({nativeFieldNotificationTarget:async(a,k,id)=>{expect(a.pageRequest).toBeUndefined();expect(k).toBe(kind);expect(id).toBe('native');return {href};}});
  expect(await f.app.visibleNotifications(actor,[{...notice,record_type:kind==='operations'?'operational_exception':'collaboration_action',record_id:'native'}])).toMatchObject([{href}]);
 });
 test.each([403,404,503])('native denial/failure %s never falls back to legacy',async status=>{
  const f=notifications({nativeFieldNotificationTarget:async()=>{throw new BusinessRuleError(status,'NATIVE_WITHDRAWN','Unavailable');}}),read=()=>f.app.visibleNotifications(actor,[{...notice,record_type:'operational_exception'}]);
  if(status===503)await expect(read()).rejects.toMatchObject({status});else expect(await read()).toEqual([]);
 });
 test('a legacy partition still uses its owner reader',async()=>{
  let calls=0;const f=notifications({operationsExceptionDetail:async()=>{calls++;return {} as Awaited<ReturnType<StaffNotificationPorts['operationsExceptionDetail']>>;}});
  expect(await f.app.visibleNotifications(actor,[{...notice,record_type:'operational_exception',record_id:'legacy'}])).toMatchObject([{href:'/operations/legacy'}]);expect(calls).toBe(1);
 });
});

import {mergeCollaborationReadModels,validFieldCollaborationReadModel,type CollaborationWorkReadModel} from '@erpx/collaboration-ui/lib/collaboration-work-read-model';
describe('Collaboration consumer partition composition',()=>{
 const legacy:CollaborationWorkReadModel={relations:[{id:'legacy',source_type:'support_ticket',target_type:'support_ticket'}],cards:[],people:[{id:'person',name:'Current'}],sourceTypes:['support_ticket'],canWrite:true,canReview:false};
 const native:CollaborationWorkReadModel={relations:[{id:'native',source_type:'field_service_order',target_type:'support_ticket',source_id:'order',target_id:'ticket',version:1}],cards:[],people:[{id:'person',name:'Current'}],sourceTypes:['field_service_order','support_ticket'],cardSourceTypes:['field_service_order'],fieldOnlyRelations:true,canWrite:true,canReview:true};
 test('retains both owner partitions and typed card scopes without duplicating people',()=>{expect(validFieldCollaborationReadModel(native)).toBe(true);const result=mergeCollaborationReadModels(legacy,native);expect(result.relations.map(row=>row.id)).toEqual(['legacy','native']);expect(result.people).toHaveLength(1);expect(result.cardSourceTypes).toEqual(['support_ticket','field_service_order']);expect(result.canReview).toBe(false);});
 test('rejects legacy leakage and overlapping owner identities instead of hiding duplicates',()=>{expect(()=>mergeCollaborationReadModels({...legacy,relations:native.relations},native)).toThrow('COLLABORATION_CONSUMER_PARTITION_DRIFT');expect(()=>mergeCollaborationReadModels({...legacy,relations:[{...legacy.relations[0],id:'native'}]},native)).toThrow('COLLABORATION_CONSUMER_PARTITION_DRIFT');});
 test('native card scope cannot silently expand to Support cards',()=>{expect(validFieldCollaborationReadModel({...native,cardSourceTypes:['field_service_order','support_ticket']})).toBe(false);expect(validFieldCollaborationReadModel({...native,fieldOnlyRelations:false})).toBe(false);});
});

// Native Records and session authority are qualified by the PostgreSQL HTTP
// suite. These cases exercise only the private Next read-model boundary.
describe('native Field Inbox transport',()=>{
 test('the reader/state factories stay intra-file (live wrappers keep the transport)',async()=>{
  const transport=await import('../../../modules/collaboration/server/src/adapters/native-field-inbox');
  expect('createNativeFieldInboxReader' in transport).toBe(false);
  expect('createNativeFieldInboxState' in transport).toBe(false);
  expect(typeof transport.nativeFieldInboxCandidates).toBe('function');
  expect(typeof transport.nativeFieldInboxState).toBe('function');
 });
});

test('forwards the current SSR session only to the matching native Holding',async()=>{
 const received: {host?:string;cookie?:string}[]=[];
 const server=createServer((request,response)=>{
  received.push({host:request.headers.host,cookie:request.headers.cookie});
  request.resume();
  response.writeHead(200,{'content-type':'application/json'}).end(JSON.stringify({data:{sql:'SELECT 1',values:[]}}));
 });
 await new Promise<void>(done=>server.listen(0,'127.0.0.1',done));
 const address=server.address();
 if(!address||typeof address==='string')throw new Error('Expected a loopback address');
 vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG',JSON.stringify({privateBaseUrl:`http://127.0.0.1:${address.port}`,timeoutMs:1000,holdings:[{origin:'https://acme.example.test',holdingSlug:actor.holdingSlug,holdingId:actor.holdingId}]}));
 let host='acme.example.test';
 vi.resetModules();
 vi.doMock('next/headers',()=>({headers:async()=>new Headers({host,cookie:'session=fixture'})}));
 try {
  const {nativeNotificationStatement}=await import('../../../modules/collaboration/server/src/adapters/native-notification-statement');
  const statement={bind:vi.fn()};
  const db={prepare:()=>statement} as unknown as Parameters<typeof nativeNotificationStatement>[0];
  const input={companyId:actor.companyId,userId:actor.userId,recordType:'pos_register',recordId:'registers',recordVersion:1,message:'Fixture'};
  await nativeNotificationStatement(db,actor,input,'fixture-key',1);
  host='other.example.test';
  await nativeNotificationStatement(db,actor,input,'fixture-key',1);
  expect(received).toEqual([{host:'acme.example.test',cookie:'session=fixture'},{host:'acme.example.test',cookie:undefined}]);
 } finally {
  vi.doUnmock('next/headers');
  vi.resetModules();
  vi.unstubAllEnvs();
  await new Promise<void>(done=>server.close(()=>done()));
 }
});

test('POS kinds fail closed outside a request scope without reaching the Company system route',async()=>{
 const received:string[]=[];
 const server=createServer((request,response)=>{received.push(request.url??'');request.resume();response.writeHead(200,{'content-type':'application/json'}).end(JSON.stringify({data:{sql:'SELECT 1',values:[]}}));});
 await new Promise<void>(done=>server.listen(0,'127.0.0.1',done));
 const address=server.address();if(!address||typeof address==='string')throw new Error('Expected a loopback address');
 vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG',JSON.stringify({privateBaseUrl:`http://127.0.0.1:${address.port}`,timeoutMs:1000,holdings:[{origin:'https://acme.example.test',holdingSlug:actor.holdingSlug,holdingId:actor.holdingId}]}));
 vi.resetModules();
 vi.doMock('next/headers',()=>({headers:async()=>{throw new Error('`headers()` was called outside a request scope.');}}));
 try{
  const {nativeNotificationStatement}=await import('../../../modules/collaboration/server/src/adapters/native-notification-statement');
  const db={prepare:()=>({bind:vi.fn()})} as unknown as Parameters<typeof nativeNotificationStatement>[0];
  for(const kind of ['pos_registers','pos_sale','pos_registers_front','pos_settings']){
   await expect(nativeNotificationStatement(db,actor,{companyId:actor.companyId,userId:actor.userId,recordType:'pos_register',recordId:'registers',recordVersion:1,message:'Fixture',kind},'fixture-key',1)).rejects.toMatchObject({status:503,code:'NATIVE_COLLABORATION_AUTHORITY_INVALID'});
  }
  expect(received).toEqual([]);
 }finally{vi.doUnmock('next/headers');vi.resetModules();vi.unstubAllEnvs();await new Promise<void>(done=>server.close(()=>done()));}
});

test('POS kinds require the exact Holding and Company and forward the session only on the canonical Holding host',async()=>{
 const received:{host?:string;cookie?:string;url?:string}[]=[];
 const server=createServer((request,response)=>{received.push({host:request.headers.host,cookie:request.headers.cookie,url:request.url});request.resume();response.writeHead(200,{'content-type':'application/json'}).end(JSON.stringify({data:{sql:'SELECT 1',values:[]}}));});
 await new Promise<void>(done=>server.listen(0,'127.0.0.1',done));
 const address=server.address();if(!address||typeof address==='string')throw new Error('Expected a loopback address');
 vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG',JSON.stringify({privateBaseUrl:`http://127.0.0.1:${address.port}`,timeoutMs:1000,holdings:[{origin:'https://acme.example.test',holdingSlug:actor.holdingSlug,holdingId:actor.holdingId}]}));
 let host='ACME.EXAMPLE.TEST:443';
 vi.resetModules();
 vi.doMock('next/headers',()=>({headers:async()=>new Headers({host,cookie:'session=fixture'})}));
 try{
  const {nativeNotificationStatement}=await import('../../../modules/collaboration/server/src/adapters/native-notification-statement');
  const db={prepare:()=>({bind:vi.fn()})} as unknown as Parameters<typeof nativeNotificationStatement>[0];
  const input={companyId:actor.companyId,userId:actor.userId,recordType:'pos_register',recordId:'registers',recordVersion:1,message:'Fixture',kind:'pos_registers'};
  await nativeNotificationStatement(db,actor,input,'fixture-key',1);
  expect(received).toEqual([{host:'acme.example.test',cookie:'session=fixture',url:`/api/v1/holdings/${actor.holdingSlug}/collaboration/notification-statement`}]);
  host='other.example.test';
  await expect(nativeNotificationStatement(db,actor,{...input,kind:'pos_sale'},'fixture-key',1)).rejects.toMatchObject({status:503,code:'NATIVE_COLLABORATION_AUTHORITY_INVALID'});
  host='acme.example.test';
  await expect(nativeNotificationStatement(db,actor,{...input,companyId:'other-company'},'fixture-key',1)).rejects.toMatchObject({status:503,code:'NATIVE_COLLABORATION_AUTHORITY_INVALID'});
  await expect(nativeNotificationStatement(db,{...actor,holdingId:'other-holding'},input,'fixture-key',1)).rejects.toMatchObject({status:503,code:'NATIVE_COLLABORATION_AUTHORITY_INVALID'});
  expect(received).toHaveLength(1);
 }finally{vi.doUnmock('next/headers');vi.resetModules();vi.unstubAllEnvs();await new Promise<void>(done=>server.close(()=>done()));}
});

test('outside a request scope only byte-identical system-planner kinds fall back; every other kind fails closed before HTTP',async()=>{
 const received:string[]=[];
 const server=createServer((request,response)=>{received.push(request.url??'');request.resume();response.writeHead(200,{'content-type':'application/json'}).end(JSON.stringify({data:{sql:'SELECT 1',values:[]}}));});
 await new Promise<void>(done=>server.listen(0,'127.0.0.1',done));
 const address=server.address();if(!address||typeof address==='string')throw new Error('Expected a loopback address');
 vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG',JSON.stringify({privateBaseUrl:`http://127.0.0.1:${address.port}`,timeoutMs:1000,holdings:[{origin:'https://acme.example.test',holdingSlug:actor.holdingSlug,holdingId:actor.holdingId}]}));
 vi.resetModules();
 vi.doMock('next/headers',()=>({headers:async()=>{throw new Error('`headers()` was called outside a request scope.');}}));
 try{
  const {nativeNotificationStatement}=await import('../../../modules/collaboration/server/src/adapters/native-notification-statement');
  const statement={bind:vi.fn()};
  const db={prepare:()=>statement} as unknown as Parameters<typeof nativeNotificationStatement>[0];
  const base={companyId:actor.companyId,userId:actor.userId,recordType:'post',recordId:'record',recordVersion:1,message:'Fixture'};
  for(const kind of ['legal_law_source','social_agent_reply','collaboration_card_history','customer_portal','payroll_advance','explicit']){
   await expect(nativeNotificationStatement(db,actor,{...base,kind},'fixture-key',1)).rejects.toMatchObject({status:503,code:'NATIVE_COLLABORATION_AUTHORITY_INVALID'});
  }
  await expect(nativeNotificationStatement(db,actor,{...base,kind:'organization_change',companyId:'other-company'},'fixture-key',1)).rejects.toMatchObject({status:503,code:'NATIVE_COLLABORATION_AUTHORITY_INVALID'});
  await expect(nativeNotificationStatement(db,actor,{...base,companyId:'other-company'},'fixture-key',1)).rejects.toMatchObject({status:503,code:'NATIVE_COLLABORATION_AUTHORITY_INVALID'});
  expect(received).toEqual([]);
  await nativeNotificationStatement(db,actor,{...base,kind:'organization_change'},'fixture-key',1);
  await nativeNotificationStatement(db,actor,base,'fixture-key',1);
  expect(received).toEqual(Array(2).fill(`/api/v1/companies/${actor.companyId}/collaboration/notification-statement`));
 }finally{vi.doUnmock('next/headers');vi.resetModules();vi.unstubAllEnvs();await new Promise<void>(done=>server.close(()=>done()));}
});

test('customer_portal no longer bypasses the exact Holding authority',async()=>{
 const received:string[]=[];
 const server=createServer((request,response)=>{received.push(request.url??'');request.resume();response.writeHead(200,{'content-type':'application/json'}).end(JSON.stringify({data:{sql:'SELECT 1',values:[]}}));});
 await new Promise<void>(done=>server.listen(0,'127.0.0.1',done));
 const address=server.address();if(!address||typeof address==='string')throw new Error('Expected a loopback address');
 vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG',JSON.stringify({privateBaseUrl:`http://127.0.0.1:${address.port}`,timeoutMs:1000,holdings:[{origin:'https://acme.example.test',holdingSlug:actor.holdingSlug,holdingId:actor.holdingId}]}));
 vi.resetModules();
 vi.doMock('next/headers',()=>({headers:async()=>new Headers({host:'acme.example.test',cookie:'session=fixture'})}));
 try{
  const {nativeNotificationStatement}=await import('../../../modules/collaboration/server/src/adapters/native-notification-statement');
  const db={prepare:()=>({bind:vi.fn()})} as unknown as Parameters<typeof nativeNotificationStatement>[0];
  const input={companyId:actor.companyId,userId:'',recordType:'commerce_order',recordId:'order',recordVersion:1,message:'Fixture',kind:'customer_portal'};
  await nativeNotificationStatement(db,actor,input,'fixture-key',1);
  expect(received).toEqual([`/api/v1/holdings/${actor.holdingSlug}/collaboration/notification-statement`]);
  await expect(nativeNotificationStatement(db,{...actor,holdingId:'other-holding'},input,'fixture-key',1)).rejects.toMatchObject({status:503,code:'NATIVE_COLLABORATION_AUTHORITY_INVALID'});
  expect(received).toHaveLength(1);
 }finally{vi.doUnmock('next/headers');vi.resetModules();vi.unstubAllEnvs();await new Promise<void>(done=>server.close(()=>done()));}
});

test('ambiguous or non-canonical Holding configuration fails closed before HTTP',async()=>{
 const received:string[]=[];
 const server=createServer((request,response)=>{received.push(request.url??'');request.resume();response.writeHead(200,{'content-type':'application/json'}).end(JSON.stringify({data:{sql:'SELECT 1',values:[]}}));});
 await new Promise<void>(done=>server.listen(0,'127.0.0.1',done));
 const address=server.address();if(!address||typeof address==='string')throw new Error('Expected a loopback address');
 vi.resetModules();
 vi.doMock('next/headers',()=>({headers:async()=>new Headers({host:'acme.example.test',cookie:'session=fixture'})}));
 try{
  const {nativeNotificationStatement}=await import('../../../modules/collaboration/server/src/adapters/native-notification-statement');
  const db={prepare:()=>({bind:vi.fn()})} as unknown as Parameters<typeof nativeNotificationStatement>[0];
  const input={companyId:actor.companyId,userId:actor.userId,recordType:'pos_register',recordId:'registers',recordVersion:1,message:'Fixture',kind:'pos_registers'};
  for(const holdings of [
   [{origin:'https://acme.example.test/evil',holdingSlug:actor.holdingSlug,holdingId:actor.holdingId}],
   [{origin:'https://acme.example.test',holdingSlug:actor.holdingSlug,holdingId:actor.holdingId},{origin:'https://acme.example.test',holdingSlug:actor.holdingSlug,holdingId:'other-holding'}],
  ]){
   vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG',JSON.stringify({privateBaseUrl:`http://127.0.0.1:${address.port}`,timeoutMs:1000,holdings}));
   await expect(nativeNotificationStatement(db,actor,input,'fixture-key',1)).rejects.toMatchObject({status:503,code:'NATIVE_COLLABORATION_CONFIGURATION_INVALID'});
  }
  expect(received).toEqual([]);
 }finally{vi.doUnmock('next/headers');vi.resetModules();vi.unstubAllEnvs();await new Promise<void>(done=>server.close(()=>done()));}
});

test('a direct server read outside a request scope yields no native overlay instead of throwing',async()=>{
 const envKey='ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG',previous=process.env[envKey];
 process.env[envKey]='{"privateBaseUrl":"http://127.0.0.1:43117","timeoutMs":250,"holdings":[]}';
 const fieldActor={...actor,modules:['field_service'],iam:{permissions:['records.read']}} as WorkContext;
 vi.resetModules();
 vi.doMock('next/headers',()=>({headers:async()=>{throw new Error('`headers()` was called outside a request scope.');}}));
 try{
  const {nativeFieldInboxCandidates}=await import('../../../modules/collaboration/server/src/adapters/native-field-inbox');
  await expect(nativeFieldInboxCandidates(fieldActor,{all:true,search:'',limit:100})).resolves.toEqual([]);
 }finally{
  vi.doUnmock('next/headers');
  vi.resetModules();
  if(previous===undefined)delete process.env[envKey];else process.env[envKey]=previous;
 }
});
test('a non-scope header failure is not swallowed as an absent overlay',async()=>{
 const envKey='ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG',previous=process.env[envKey];
 process.env[envKey]='{"privateBaseUrl":"http://127.0.0.1:43117","timeoutMs":250,"holdings":[]}';
 const fieldActor={...actor,modules:['field_service'],iam:{permissions:['records.read']}} as WorkContext;
 vi.resetModules();
 vi.doMock('next/headers',()=>({headers:async()=>{throw new Error('unexpected storage failure');}}));
 try{
  const {nativeFieldInboxCandidates}=await import('../../../modules/collaboration/server/src/adapters/native-field-inbox');
  await expect(nativeFieldInboxCandidates(fieldActor,{all:true,search:'',limit:100})).rejects.toThrow('unexpected storage failure');
 }finally{
  vi.doUnmock('next/headers');
  vi.resetModules();
  if(previous===undefined)delete process.env[envKey];else process.env[envKey]=previous;
 }
});

describe('Native social revision read transport',()=>{
 // Lane 247 retired nativePostRevisions (zero prod consumers;
 // revision reads enter through the Rust ingress pinned below).
 test('the TS transport wrapper is absent from the native social page',()=>{
  const page=readFileSync(resolve(process.cwd(),'modules/collaboration/server/src/public/native-social-page.ts'),'utf8');
  expect(page).not.toContain('nativePostRevisions');
 });
});

describe('Apps API v1 native route cutover',()=>{
 const root=resolve(process.cwd());
 const read=(path:string)=>readFileSync(resolve(root,path),'utf8');
 const routes='products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/';
 afterEach(()=>{vi.unstubAllGlobals();delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;});

 test('Feed list and comments use Rust ingress and collaboration/stories retain their declarations',()=>{
  const collab=read(routes+'collaboration/route.ts'),stories=read(routes+'stories/route.ts');
  for(const folder of [routes,'apps/launcher/src/app/api/v1/holdings/[holdingSlug]/','apps/compat/src/app/api/v1/holdings/[holdingSlug]/']){
   expect(existsSync(resolve(root,folder+'feed/route.ts'))).toBe(false);
   expect(existsSync(resolve(root,folder+'posts/[id]/comments/route.ts'))).toBe(false);
  }
  const gateway=read('scripts/local/native-cutover-routes.ts');
  expect(gateway).toContain('owner === "feed" && segment === undefined) return "social"');
  expect(gateway).toContain('const [action] = tail;');
  expect(gateway).toContain('action === "comments"');
  expect(gateway).toContain('if (method === "PUT" && isHoldingSocialActionPath(url, holdingSlug)) return "social";');
  expect(collab).not.toContain('collaborationWorkspace');
  expect(collab).not.toContain('nativeCollaborationAvailable');
  expect(collab).toContain('nativeCollaborationWorkspace(r,');
  expect(stories).not.toContain('nativeSocialAvailable');
  expect(stories).toContain('nativeCreateStory(request');
  // No native GET /stories handler exists yet, so the TS reader stays authoritative.
  expect(stories).toContain('listStories(actor.holdingId, actor)');
 });

 test('native routers are mounted and their owners execute SQL in Rust',()=>{
  const social=read('modules/collaboration/server/src/adapters/social_http.rs');
  const work=read('modules/collaboration/server/src/adapters/collaboration_work_http.rs');
  const feedSql=read('modules/collaboration/server/src/adapters/social.rs');
  const workSql=read('modules/collaboration/server/src/adapters/collaboration_work_pg.rs');
  const mount=read('platform/composition/src/private_development_api.rs');
  expect(social).toContain('"/api/v1/holdings/{holding_slug}/feed"');
  expect(social).toContain('"/api/v1/holdings/{holding_slug}/stories"');
  expect(work).toContain('"/api/v1/holdings/{holding_slug}/collaboration"');
  expect(feedSql).toContain('SELECT p.id,p.kind,p.author_id');
  expect(workSql).toContain('SELECT a.version,a.role,a.modules_json');
  expect(mount).toContain('social_http::social_router(social_targets)');
  expect(mount).toContain('collaboration_work_router(');
 });

 test('native workspace and command transports preserve the owner wire shape and command key',async()=>{
  process.env.ERPX_NATIVE_COLLABORATION_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3105',timeoutMs:1000});
  const calls:{url:string;init:RequestInit}[]=[];
  vi.stubGlobal('fetch',vi.fn(async(url:string,init:RequestInit)=>{calls.push({url,init});return Response.json({data:{access:{canWrite:true,canReview:false},relations:[],cards:[],people:[],sourceTypes:['support_ticket']}});}));
  const {nativeCollaborationWorkspace,nativeCollaborationCommand}=await import('@erpx/collaboration-server/public/native-collaboration-page');
  const req=new Request('https://acme.jesadakorn.com/collaboration',{headers:{cookie:'session',origin:'https://acme.jesadakorn.com'}});
  expect(await nativeCollaborationWorkspace(req,'acme')).toMatchObject({access:{canWrite:true},sourceTypes:['support_ticket']});
  expect(calls[0]!.url).toBe('http://127.0.0.1:3105/api/v1/holdings/acme/collaboration');
  expect(calls[0]!.init.method).toBe('GET');
  const body='{"entity":"relation","sourceType":"support_ticket","sourceId":"a","targetType":"field_service_order","targetId":"b","relation":"related","reason":"Because"}';
  expect(await nativeCollaborationCommand(req,'acme',body,'collab-key-0001')).toMatchObject({access:{canWrite:true}});
  expect(calls[1]!.init.method).toBe('POST');
  expect((calls[1]!.init.headers as Headers).get('idempotency-key')).toBe('collab-key-0001');
 });
});

describe('Native aggregate Social page request', () => {
 afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllEnvs();
 });

 test('sends the rendered Company and Department with the signed browser session', async () => {
  vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG', JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3105', timeoutMs: 1000 }));
  const incoming = new Headers({
   host: 'holding.example.test',
   cookie: 'session=fictional',
   'x-erpx-context-company': 'stale-company',
   'x-erpx-workspace-department': 'stale-department',
   'x-erpx-social-page-context': 'untrusted',
  });
  const selected = {
   ...actor,
   authority: { sessionId: 'fictional-session', revision: 4, assignmentVersion: 7 },
   scope: { ...actor.scope, kind: 'department' as const, branchId: 'branch-id', branchSlug: 'phuket', departmentId: 'department-id', departmentSlug: 'showroom', departmentName: 'Showroom' },
  };
  const transport = await import('@erpx/platform-runtime-server/public/native-http');
  const request = vi.spyOn(transport, 'nativeRequest').mockResolvedValue(Response.json({ data: {
   posts: [], milestones: [], options: { branches: [], audiences: [], projects: [] }, moderate: false, post: null,
  } }));
  const { nativeSocialPageDataSSR } = await import('@erpx/collaboration-server/public/native-social-page');
  await expect(nativeSocialPageDataSSR(selected, { tag: 'ครัว', skipDay: true, skipMilestones: true }, incoming)).resolves.toMatchObject({ posts: [], moderate: false });
  const [url, init] = request.mock.calls[0]!;
  expect(new URL(url).searchParams.get('tag')).toBe('ครัว');
  const outgoing = new Headers(init.headers);
  expect(Object.fromEntries(outgoing)).toMatchObject({
   host: 'holding.example.test',
   cookie: 'session=fictional',
   'x-erpx-context-company': 'company',
   'x-erpx-context-assignment': 'assignment',
   'x-erpx-context-revision': '4',
   'x-erpx-context-assignment-version': '7',
   'x-erpx-workspace-branch': 'phuket',
   'x-erpx-workspace-department': 'showroom',
   'x-erpx-social-page-context': expect.stringMatching(/^[a-f0-9]{64}$/),
  });
 });

 test('uses the native source-only decision for a direct thread without requesting the mode', async () => {
  vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG', JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3105', timeoutMs: 1000 }));
  const transport = await import('@erpx/platform-runtime-server/public/native-http');
  const post = { id: 'hotel-post', body: 'Hotel handoff' };
  const options = { branches: [], audiences: [], projects: [] };
  const request = vi.spyOn(transport, 'nativeRequest').mockResolvedValue(Response.json({ data: {
   posts: [post], milestones: [], options, moderate: false, sourceOnly: true, post,
  } }));
  const { nativeSocialPageDataSSR } = await import('@erpx/collaboration-server/public/native-social-page');
  const selected = { ...actor, authority: { sessionId: 'fictional-session', revision: 4, assignmentVersion: 7 } };
  const incoming = new Headers({ host: 'holding.example.test', cookie: 'session=fictional' });
  await expect(nativeSocialPageDataSSR(selected, { postId: post.id }, incoming))
   .resolves.toMatchObject({ sourceOnly: true, posts: [post], post, options });
  const url = request.mock.calls[0]![0];
  expect(url.searchParams.get('postId')).toBe(post.id);
  expect(url.searchParams.has('sourceOnly')).toBe(false);
 });

 test('checks a proposed source role using the signed Account and its exact version without a selected role', async () => {
  vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG', JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3105', timeoutMs: 1000 }));
  const transport = await import('@erpx/platform-runtime-server/public/native-http');
  const request = vi.spyOn(transport, 'nativeRequest')
   .mockResolvedValueOnce(Response.json({data:{eligible:true}}))
   .mockResolvedValueOnce(Response.json({data:{eligible:false}}));
  const { nativeSocialSourceEntry } = await import('@erpx/collaboration-server/public/native-social-page');
  const access = {
   scope: { kind: 'department' as const, holdingId: actor.holdingId, holdingSlug: 'holding', holdingName: 'Holding', companyId: 'company',
    branchId: 'branch-id', branchSlug: 'phuket', departmentId: 'department-id', departmentSlug: 'showroom', departmentName: 'Showroom' },
   requestHeaders: new Headers({host:'holding.example.test',cookie:'session=fictional','x-erpx-context-assignment':'unused-from-browser'}),
  };
  const assignment = {id:'proposed',version:7};
  await expect(nativeSocialSourceEntry(access, assignment, 'hotel-post')).resolves.toEqual({purchasePurpose:'history'});
  await expect(nativeSocialSourceEntry(access, assignment, 'missing-post')).resolves.toBeNull();
  const [url, init] = request.mock.calls[0]!;
  expect(url.pathname).toBe('/api/v1/holdings/holding/posts/hotel-post/source-entry');
  expect(Object.fromEntries(url.searchParams)).toEqual({companyId:'company',assignmentId:'proposed',assignmentVersion:'7'});
  expect(init.headers).toEqual({host:'holding.example.test',accept:'application/json',cookie:'session=fictional',
   'x-erpx-workspace-branch':'phuket','x-erpx-workspace-department':'showroom'});
  await expect(nativeSocialSourceEntry(access, {id:'invalid',version:0}, 'hotel-post')).resolves.toBeNull();
  expect(request).toHaveBeenCalledTimes(2);
 });

 test('refuses to infer Company or role from the incoming headers when the rendered authority is missing', async () => {
  vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG', JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3105', timeoutMs: 1000 }));
  const incoming = new Headers({ host: 'holding.example.test', 'x-erpx-context-company': 'stale-company' });
  const transport = await import('@erpx/platform-runtime-server/public/native-http');
  const request = vi.spyOn(transport, 'nativeRequest');
  const { nativeSocialPageDataSSR } = await import('@erpx/collaboration-server/public/native-social-page');
  await expect(nativeSocialPageDataSSR(actor, {}, incoming)).rejects.toMatchObject({ code: 'NATIVE_COLLABORATION_CONTEXT_CHANGED', status: 403 });
  expect(request).not.toHaveBeenCalled();
 });
});

describe('staff notification chunked reads stay within plan body budgets',()=>{
 const scope=(where:string,args:unknown[]=[]):NotificationScope=>({where,args});
 test('intersection across chunks equals the unsplit AND, preserving order and native rows',async()=>{
  type Row={id:string;pass:Record<string,boolean>;created_at:number};
  const rows:Row[]=[
   {id:'native-1',pass:{s0:true,s1:true,s2:true},created_at:30},
   {id:'legacy-all',pass:{s0:true,s1:true,s2:true},created_at:20},
   {id:'legacy-no-s1',pass:{s0:true,s1:false,s2:true},created_at:25},
   {id:'legacy-no-s0',pass:{s0:false,s1:true,s2:true},created_at:15},
   {id:'legacy-none',pass:{s0:false,s1:false,s2:false},created_at:10},
  ];
  const scopes=[scope('s0'+'x'.repeat(7000),['s0']),scope('s1'+'x'.repeat(7000),['s1']),scope('s2'+'x'.repeat(7000),['s2'])];
  const calls:{predicate:string,args:unknown[]}[]=[];
  const read=async(predicate:string,args:readonly unknown[])=>{
   calls.push({predicate,args:[...args]});
   const wanted=args.slice(3).map(String);
   return rows.filter(row=>wanted.every(name=>row.pass[name]));
  };
  const merged=await notificationChunkedRead(read,scopes,['head-json','company-1','user-1'],[],);
  expect(merged.map(row=>row.id)).toEqual(['native-1','legacy-all']);
  expect(calls.length).toBeGreaterThan(1);
  for(const call of calls){
   expect(call.args[0]).toBe('head-json');
   expect(call.args[1]).toBe('company-1');
   expect(call.args[2]).toBe('user-1');
  }
 });
 test('one chunk passes the joined predicate and full bind order through unchanged',async()=>{
  const scopes=[scope('TRUE',[1]),scope('p2',[2])];
  const calls:{predicate:string,args:unknown[]}[]=[];
  const read=async(predicate:string,args:readonly unknown[])=>{calls.push({predicate,args:[...args]});return [{id:'r1'}];};
  await expect(notificationChunkedRead(read,scopes,['json','company','user'],['cursor',10])).resolves.toEqual([{id:'r1'}]);
  expect(calls).toEqual([{predicate:'TRUE AND p2',args:['json','company','user',1,2,'cursor',10]}]);
 });
});

describe('oversized notification scope expansion',()=>{
 test('expands an oversized OR scope into bind-tracked alternatives through the chunked read',async()=>{
  const { notificationChunkedRead: chunkedRead } = await import("../../../modules/collaboration/server/src/adapters/notification-chunks");
  const left=`a${'x'.repeat(13000)}=?`,right=`b${'y'.repeat(13000)}=?`;
  const calls:{predicate:string,args:unknown[]}[]=[];
  const merged=await chunkedRead(async(predicate,args)=>{calls.push({predicate,args:[...args]});return [{id:String(args[1])}];},[{where:`${left} OR ${right}`,args:['av','bv']}],['head'],[]);
  expect(calls.map(call=>call.args[1])).toEqual(['av','bv']);
  expect(calls.every(call=>call.predicate.length<=24000&&call.predicate.length>13000)).toBe(true);
  expect(merged.map(row=>row.id).sort()).toEqual(['av','bv']);
 });
});

describe('notification chunked read combo pruning',()=>{
 test('uses per-scope isolation instead of cartesian combos beyond the cap',async()=>{
  const { notificationChunkedRead: chunkedRead } = await import("../../../modules/collaboration/server/src/adapters/notification-chunks");
  const rowsByScopeAlt = (scope: string, alt: number) => [
    { id: `both-${scope}-${alt}`, created_at: 30, passScope: scope, alt },
    { id: `only-${scope}-${alt}`, created_at: 20, passScope: scope, alt },
  ];
  let calls = 0;
  const read = async (predicate: string, args: readonly unknown[]) => {
    calls++;
    const [scopeName, altText] = [String(args[1]), String(args[2])];
    return rowsByScopeAlt(scopeName, Number(altText));
  };
  const mkScope = (name: string) => ({
    where: 'big',
    args: [],
    alternatives: Array.from({ length: 20 }, (_, i) => ({ where: name, args: [name, i] })),
  });
  const merged = await chunkedRead(read, [mkScope('alpha'), mkScope('beta')], ['head'], []);
  // Per-scope isolation: 20 + 20 reads, not 400 combos. Intersection keeps
  // only rows present in both unions; fake reads key rows by scope, so the
  // intersection is legitimately empty and the read count is the assertion.
  expect(calls).toBe(40);
  expect(merged).toEqual([]);
 });
});

describe('inbox candidate chunked ordering',()=>{
 test('unions alternatives and sorts by delivered_at desc, id desc',async()=>{
  const { notificationChunkedRead: chunkedRead } = await import("../../../modules/collaboration/server/src/adapters/notification-chunks");
  const scopes = [{ where: 'big', args: [], alternatives: [
    { where: 'alt-a', args: [] },
    { where: 'alt-b', args: [] },
  ]}];
  const read = async (predicate: string) => predicate === 'alt-a'
    ? [{ id: 'b-row', delivered_at: 10 }, { id: 'a-row', delivered_at: 20 }]
    : [{ id: 'b-row', delivered_at: 10 }, { id: 'c-row', delivered_at: 20 }];
  const merged = await chunkedRead(read, scopes, ['json'], [], 'inbox-desc');
  expect(merged.map(row => row.id)).toEqual(['c-row', 'a-row', 'b-row']);
 });
});

describe('notification chunked read kind pruning',()=>{
 test('skips alternatives disjoint from candidate kinds without changing the result',async()=>{
  const { notificationChunkedRead: chunkedRead } = await import("../../../modules/collaboration/server/src/adapters/notification-chunks");
  type Row={id:string;record_type:string;created_at:number;pass:Record<string,boolean>};
  const rows:Row[]=[
   {id:'fin-1',record_type:'invoice',created_at:30,pass:{finInvoice:true,finJournal:false,count:true}},
   {id:'cnt-1',record_type:'stock_count',created_at:20,pass:{finInvoice:false,finJournal:false,count:true}},
   {id:'none-1',record_type:'invoice',created_at:10,pass:{finInvoice:true,finJournal:false,count:false}},
  ];
  let calls=0;
  const read=async(predicate:string,args:readonly unknown[])=>{
   calls++;
   const keys=args.slice(1).map(String).filter(a=>a.startsWith('pass:')).map(a=>a.slice(5));
   let result=rows.filter(row=>keys.every(k=>row.pass[k]));
   if(predicate.startsWith('NOT (record_type IN')) result=result.filter(row=>row.record_type!=='stock_count'&&row.record_type!=='inventory_stock_count');
   if(predicate.startsWith('record_type NOT IN')) result=result.filter(row=>row.record_type!=='invoice'&&row.record_type!=='journal');
   return result;
  };
  const scopes=[
   {where:'scope-fin',args:[],alternatives:[
     {where:`record_type='invoice'`,args:['pass:finInvoice']},
     {where:`record_type NOT IN ('invoice','journal')`,args:[]},
     ...Array.from({length:38},()=>({where:`record_type='journal'`,args:['pass:finJournal']})),
   ]},
   {where:'scope-count',args:[],alternatives:[
     {where:`record_type IN ('stock_count','inventory_stock_count')`,args:['pass:count']},
     {where:`NOT (record_type IN ('stock_count','inventory_stock_count'))`,args:[]},
   ]},
   {where:'TRUE',args:[]},
  ];
  const merged=await chunkedRead(read,scopes,['[]'],[]);
  expect(merged.map(r=>r.id)).toEqual(['fin-1','cnt-1','none-1']);
  // Cheapest-first: count (2 alts) runs first, finance prunes journal alt;
  // TRUE scope skipped. Reads = 2 (count) + 2 (finance invoice + pass-through).
  expect(calls).toBe(4);
 });
 test('shadow combined finance alternative still runs for journal-only candidates',async()=>{
  const { notificationChunkedRead: chunkedRead } = await import("../../../modules/collaboration/server/src/adapters/notification-chunks");
  type Row={id:string;record_type:string;created_at:number;pass:Record<string,boolean>};
  const rows:Row[]=[
   {id:'j1',record_type:'journal',created_at:30,pass:{cheap:true,combined:true,initial:false,passThrough:false}},
   {id:'i1',record_type:'invoice',created_at:20,pass:{cheap:false,combined:false,initial:false,passThrough:false}},
  ];
  const called:string[]=[];
  const read=async(predicate:string,args:readonly unknown[])=>{
   const tags=args.slice(1).map(String);
   called.push(tags.find(t=>t.startsWith('mode:')) ?? predicate);
   if(tags.includes('mode:cheap')) return rows.filter(r=>r.pass.cheap);
   if(tags.includes('mode:combined')) return rows.filter(r=>r.pass.combined);
   if(tags.includes('mode:initial')) return rows.filter(r=>r.record_type==='journal'&&r.pass.initial);
   if(tags.includes('mode:passThrough')) return rows.filter(r=>r.pass.passThrough);
   return [];
  };
  const scopes=[
   {where:'TRUE',args:[]},
   {where:'cheap',args:[],alternatives:[{where:`record_type='journal'`,args:['mode:cheap']}]},
   {where:'finance-shadow',args:[],alternatives:[
     {where:`(record_type NOT IN ('invoice','journal','refund','supplier_batch'))`,args:['mode:passThrough']},
     ...Array.from({length:64},()=>({where:`(record_type='journal' AND EXISTS(SELECT 1 FROM finance_journals d WHERE d.id=record_id))`,args:['mode:initial']})),
     {where:`(record_type IN ('invoice','refund','supplier_batch') OR (record_type='journal' AND NOT EXISTS(SELECT 1 FROM finance_journals d WHERE d.id=record_id)))`,args:['mode:combined']},
   ]},
  ];
  const merged=await chunkedRead(read,scopes,['[]'],[]);
  expect(merged.map(r=>r.id)).toEqual(['j1']);
  // 1 cheap + 1 pass-through + 64 journal-initial + 1 combined (journal present).
  expect(called.filter(t=>t==='mode:initial').length).toBe(64);
  expect(called.filter(t=>t==='mode:combined').length).toBe(1);
  expect(called.length).toBe(67);
 });
 test('enforced finance/count shapes prune disjoint kinds at builder scale',async()=>{
  const { notificationChunkedRead: chunkedRead } = await import("../../../modules/collaboration/server/src/adapters/notification-chunks");
  type Row={id:string;record_type:string;created_at:number};
  const rows:Row[]=[
   {id:'i1',record_type:'invoice',created_at:30},
   {id:'s1',record_type:'stock_count',created_at:20},
   {id:'r1',record_type:'refund',created_at:10},
  ];
  const called:Record<string,number>={};
  const read=async(predicate:string,args:readonly unknown[])=>{
   void predicate;
   const tag=args.slice(1).map(String).find(t=>t.startsWith('mode:')) ?? 'none';
   called[tag]=(called[tag] ?? 0)+1;
   if(tag==='mode:cheap') return [rows[0],rows[1]];
   if(tag==='mode:countPass') return [rows[0]];
   if(tag==='mode:countBranch') return [rows[1]];
   if(tag==='mode:finPass') return [rows[1]];
   if(tag==='mode:invoiceDoc') return [rows[0]];
   if(tag==='mode:refundDoc') return [rows[2]];
   return [];
  };
  const doc=(kind:string,tag:string)=>Array.from({length:11},()=>({where:`((SELECT 1 FROM finance_notice_scope) AND (record_type='${kind}' AND EXISTS(SELECT 1 FROM finance_docs d WHERE d.id=record_id)))`,args:[tag]}));
  const scopes=[
   {where:'cheap',args:[],alternatives:[{where:`module_id<>'finance'`,args:['mode:cheap']}]},
   {where:'count',args:[],alternatives:[
     {where:`NOT (staff_notifications.record_type IN ('stock_count','inventory_stock_count'))`,args:['mode:countPass']},
     ...Array.from({length:5},()=>({where:`(staff_notifications.record_type IN ('stock_count','inventory_stock_count') AND EXISTS(SELECT 1 FROM c WHERE c.id=staff_notifications.record_id))`,args:['mode:countBranch']})),
   ]},
   {where:'finance',args:[],alternatives:[
     {where:`(record_type NOT IN ('invoice','journal','refund','supplier_batch'))`,args:['mode:finPass']},
     ...Array.from({length:64},()=>({where:`(record_type='journal' AND EXISTS(SELECT 1 FROM finance_journals d WHERE d.id=record_id))`,args:['mode:initial']})),
     ...doc('journal','mode:journalDoc'),
     ...doc('invoice','mode:invoiceDoc'),
     ...doc('refund','mode:refundDoc'),
     ...doc('supplier_batch','mode:supplierDoc'),
   ]},
  ];
  const merged=await chunkedRead(read,scopes,['[]'],[]);
  expect(merged.map(r=>r.id)).toEqual(['i1','s1']);
  // Candidates carry {invoice, stock_count}: journal (64+11), refund (11) and
  // supplier_batch (11) alternatives are disjoint and pruned; invoice runs.
  expect(called).toEqual({'mode:cheap':1,'mode:countPass':1,'mode:countBranch':5,'mode:finPass':1,'mode:invoiceDoc':11});
 });
 test('no finance/stock candidates leaves only the pass-through reads (shadow/disabled shapes)',async()=>{
  const { notificationChunkedRead: chunkedRead } = await import("../../../modules/collaboration/server/src/adapters/notification-chunks");
  type Row={id:string;record_type:string;created_at:number};
  const rows:Row[]=[{id:'c1',record_type:'commerce_order',created_at:10}];
  const called:string[]=[];
  const read=async(predicate:string,args:readonly unknown[])=>{
   void predicate;
   const tag=args.slice(1).map(String).find(t=>t.startsWith('mode:')) ?? 'none';
   called.push(tag);
   return rows;
  };
  const scopes=[
   {where:'cheap',args:[],alternatives:[{where:`module_id<>'commerce'`,args:['mode:cheap']}]},
   {where:'count-shadow',args:[],alternatives:[
     {where:`NOT (record_type IN ('stock_count','inventory_stock_count'))`,args:['mode:countPass']},
     {where:`(record_type IN ('stock_count','inventory_stock_count') AND NOT (EXISTS(SELECT 1 FROM m WHERE m.id=record_id)))`,args:['mode:countRelevant']},
     ...Array.from({length:5},()=>({where:`(record_type IN ('stock_count','inventory_stock_count') AND EXISTS(SELECT 1 FROM c WHERE c.id=record_id))`,args:['mode:countBranch']})),
   ]},
   {where:'finance-shadow',args:[],alternatives:[
     {where:`(record_type NOT IN ('invoice','journal','refund','supplier_batch'))`,args:['mode:finPass']},
     ...Array.from({length:64},()=>({where:`(record_type='journal' AND EXISTS(SELECT 1 FROM finance_journals d WHERE d.id=record_id))`,args:['mode:initial']})),
     {where:`(record_type IN ('invoice','refund','supplier_batch') OR (record_type='journal' AND NOT EXISTS(SELECT 1 FROM finance_journals d WHERE d.id=record_id)))`,args:['mode:combined']},
   ]},
  ];
  const merged=await chunkedRead(read,scopes,['[]'],[]);
  expect(merged.map(r=>r.id)).toEqual(['c1']);
  expect(called).toEqual(['mode:cheap','mode:countPass','mode:finPass']);
 });
});
