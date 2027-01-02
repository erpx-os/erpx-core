/** Current legacy repository claimant, disposable leased PostgreSQL only. */
import {createInterface} from 'node:readline';
const input=createInterface({input:process.stdin,crlfDelay:Infinity})[Symbol.asyncIterator]();
const first=await input.next();if(first.done)throw Error('REQUEST_REQUIRED');
const request=JSON.parse(first.value) as {database:string;source:string};
const token=/^erpx_dev_rust_([a-f0-9]{32})$/.exec(request.database)?.[1];if(!token||!request.source)throw Error('OWNED_TEST_DATABASE_REQUIRED');
const raw=process.env.ERPX_TEST_ADMIN_URL;if(!raw)throw Error('TEST_ADMIN_REQUIRED');const url=new URL(raw);
if(!['postgres:','postgresql:'].includes(url.protocol)||url.search||url.hash||url.hostname!=='127.0.0.1'||!['5432','49152'].includes(url.port)||url.username!=='erpx_test_admin'||url.pathname!=='/postgres')throw Error('LOCAL_TEST_ADMIN_REQUIRED');url.pathname=`/${request.database}`;
Bun.plugin({name:'owned-test-server-only',setup(build){build.module('server-only',()=>({exports:{},loader:'object'}));}});
const {PostgresDatabase}=await import('@erpx/platform-runtime-server/adapters/runtime/postgres');const db=new PostgresDatabase({connectionString:url.href,max:1});
try{
 const lease=await db.prepare("SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=?").bind(request.database).first<{owner:string;lease:string|null}>();if(lease?.owner!=='erpx_test_admin'||lease.lease!==`erpx-rust-test:${token}`)throw Error('OWNED_TEST_LEASE_REQUIRED');
 const {repository}=await import('@erpx/files-server/adapters/attachments/service-repository');
 const holdings=(()=>{try{return JSON.parse(process.env.ERPX_NATIVE_FILES_CONFIG??'')?.holdings;}catch{throw Error('SINGLE_HOLDING_REQUIRED');}})();const trios=[...new Map((Array.isArray(holdings)?holdings:[]).filter((h:any)=>typeof h?.holdingId==='string'&&h.holdingId&&typeof h?.holdingSlug==='string'&&h.holdingSlug).map((h:any)=>[`${h.holdingId}\0${h.holdingSlug}\0${h.origin??''}`,h])).values()];if(trios.length!==1)throw Error('SINGLE_HOLDING_REQUIRED');const holding={holdingId:trios[0].holdingId,holdingSlug:trios[0].holdingSlug};const valid=(id:any)=>typeof id==='string'&&id.length>0&&id.length<=200&&!/[\s\x00-\x1f]/.test(id);if(!valid(trios[0].companyId)||!valid(trios[0].systemUserId)||!valid(trios[0].systemAssignmentId))throw Error('SYSTEM_ACTOR_REQUIRED');
 process.stdout.write('READY\n');const command=await input.next();if(command.done||command.value!=='GO')throw Error('START_REQUIRED');
 const result=await db.transaction(async tx=>repository(tx,holding).readAttachmentScanAttempts106({now:1000,arg2:61000,lease:'legacy-bun-lease',arg4:request.source,arg5:request.source,holdingId:holding.holdingId,holdingSlug:holding.holdingSlug,systemActor:true}));
 process.stdout.write(JSON.stringify({claimed:!!result}));
}finally{await db.pool.end();}
