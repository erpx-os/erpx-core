import {afterAll,beforeAll,expect,it,vi} from 'vitest';
import {createServer,type Server} from 'node:http';
import {attachmentPolicyRegistry} from '@erpx/files-server/domain/attachments/policy';
import {attachmentContent} from '@erpx/files-server/public/attachments/service';
import type {SqlDatabase,SqlStatement,FileStore} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {bufferedAttachmentRead} from '@erpx/files-server/adapters/private-attachment-reads';

const actor:WorkContext={userId:'reader',name:'Reader',email:'reader@example.test',assignmentId:'assignment',role:'employee',companyId:'company',branchId:null,departmentId:null,holdingId:'H001',holdingSlug:'example',holdingName:'Example',scope:{kind:'holding',holdingId:'H001',holdingSlug:'example',holdingName:'Example',companyId:'company'},assignmentScope:'holding',inherited:false,modules:[],assignments:[],workspaces:[]};
const targets=[...new Map(attachmentPolicyRegistry.map(policy=>[policy.targetType,policy])).values()];
const markerSql:Record<string,string>={RD_FILES_FIELD_PAYMENT_LINK:"SELECT EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND s.target_type='finance_payment' AND erpx_finance_field_payment_owned(s.target_id)) marker,EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$2 AND s.company_id=$3) scoped",RD_FILES_FIELD_JOURNAL_LINK:"SELECT EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND s.target_type='finance_journal' AND erpx_finance_field_journal_owned(s.target_id,NULL)) marker,EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$2 AND s.company_id=$3) scoped",RD_FILES_FIELD_WRITER_LINK:"SELECT EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND (s.target_type='field_service_visit' OR erpx_files_field_attachment_owned(l.attachment_id))) marker,EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$2 AND s.company_id=$3) scoped"};
const captured:Array<{url:string;headers:Record<string,string|string[]|undefined>;body:{kind?:unknown;values?:unknown;companyId?:unknown}}>=[];let server:Server,port=0;
beforeAll(async()=>{server=createServer((request,response)=>{const chunks:Buffer[]=[];request.on('data',chunk=>chunks.push(chunk));request.on('end',()=>{let body:{kind?:string;values?:unknown[]}={};try{body=JSON.parse(Buffer.concat(chunks).toString('utf8'));}catch{}captured.push({url:request.url??'',headers:request.headers,body});response.setHeader('content-type','application/json');const sql=body.kind?markerSql[body.kind]:undefined;if(!sql){response.statusCode=500;response.end(JSON.stringify({error:{code:'STUB_UNKNOWN_KIND',message:'unknown kind'}}));return;}response.end(JSON.stringify({data:{statements:[{sql,values:body.values??[]}]}}));});});await new Promise<void>((resolve,reject)=>{server.once('error',reject);server.listen(0,'127.0.0.1',resolve);});const address=server.address();if(!address||typeof address==='string')throw Error('stub server address unavailable');port=address.port;});
afterAll(async()=>{await new Promise<void>((resolve,reject)=>server.close(error=>error?reject(error):resolve()));});

/** A mutable routing hint is not an owner transaction. Every registered target
 * must fail before policy/source queries, audit writes or any private storage.
 * Native owner suites separately prove authorized reads and complete parents. */
it.each(targets)('cannot claim an owner read unit from an arbitrary snapshot for $targetType',async policy=>{
 const hint={setId:'set',targetType:policy.targetType,targetId:'target',purposeKey:policy.purposeKey,componentKind:policy.componentKinds[0],componentRef:null};
 const statement:SqlStatement={bind(){return statement;},async first<T>(){return hint as unknown as T;},async all(){throw Error('UNLEASED_SOURCE_READ');},async run(){throw Error('UNLEASED_MUTATION');},async raw(){throw Error('UNLEASED_SOURCE_READ');}};
 const prepare=vi.fn((sql:string)=>{if(!sql)throw Error('QUERY_REQUIRED');return statement;}),batch=vi.fn(async()=>{throw Error('UNLEASED_MUTATION');}),exec=vi.fn(async()=>{throw Error('UNLEASED_MUTATION');}),database:SqlDatabase={prepare,batch,exec};
 const get=vi.fn(async()=>null),put=vi.fn(async()=>null),head=vi.fn(async()=>null),remove=vi.fn(async()=>{}),list=vi.fn(async()=>({objects:[],truncated:false})),files:FileStore={get,put,head,delete:remove,list};
 const prior=process.env.ERPX_NATIVE_FILES_CONFIG;delete process.env.ERPX_NATIVE_FILES_CONFIG;
 try{await expect(attachmentContent(database,files,actor,'link','original')).rejects.toMatchObject({status:503,code:'NATIVE_FILES_UNAVAILABLE'});}finally{if(prior===undefined)delete process.env.ERPX_NATIVE_FILES_CONFIG;else process.env.ERPX_NATIVE_FILES_CONFIG=prior;}
 expect(prepare).not.toHaveBeenCalled();
 for(const operation of [batch,exec,get,put,head,remove,list])expect(operation).not.toHaveBeenCalled();
});

it.each(targets)('configured loopback guard denies an arbitrary snapshot before storage for $targetType',async({targetType})=>{
 captured.length=0;
 const markerRow=(sql:string)=>{if(sql.includes('erpx_finance_field_payment_owned')||sql.includes('erpx_finance_field_journal_owned'))return{marker:false,scoped:true};if(sql.includes('erpx_files_field_attachment_owned'))return{marker:true,scoped:true};throw Error('UNEXPECTED_MARKER_SQL');};
 const prepare=vi.fn((sql:string)=>{const statement={sql,values:[] as unknown[],bind(...values:unknown[]){statement.values.push(...values);return statement;},async first(){throw Error('UNEXPECTED_STATEMENT_FIRST');},async all(){throw Error('UNEXPECTED_STATEMENT_ALL');},async run(){throw Error('UNLEASED_MUTATION');},async raw(){throw Error('UNLEASED_SOURCE_READ');}};return statement;});
 const batch=vi.fn(async(statements:Array<{sql:string;values:unknown[]}>)=>statements.map(statement=>({results:[markerRow(statement.sql)],success:true,meta:{changes:0,duration:0}})));
 const exec=vi.fn(async()=>{throw Error('UNLEASED_MUTATION');});
 const database={prepare,batch,exec} as unknown as SqlDatabase;
 const get=vi.fn(async()=>null),put=vi.fn(async()=>null),head=vi.fn(async()=>null),remove=vi.fn(async()=>{}),list=vi.fn(async()=>({objects:[],truncated:false})),files:FileStore={get,put,head,delete:remove,list};
 const prior=process.env.ERPX_NATIVE_FILES_CONFIG;process.env.ERPX_NATIVE_FILES_CONFIG=JSON.stringify({privateBaseUrl:`http://127.0.0.1:${port}`,timeoutMs:10000,holdings:[{origin:'https://example.test',holdingSlug:'example',holdingId:'H001',companyId:'company'}]});
 try{await expect(attachmentContent(database,files,actor,'link','original')).rejects.toMatchObject({status:503,code:'FIELD_FILES_NATIVE_REQUIRED'});}finally{if(prior===undefined)delete process.env.ERPX_NATIVE_FILES_CONFIG;else process.env.ERPX_NATIVE_FILES_CONFIG=prior;}
 expect(captured.map(request=>request.body.kind)).toEqual(['RD_FILES_FIELD_PAYMENT_LINK','RD_FILES_FIELD_JOURNAL_LINK','RD_FILES_FIELD_WRITER_LINK']);
 for(const request of captured){expect(request.url).toBe('/api/v1/holdings/example/files/command-plan');expect(request.body.values).toEqual(['link','link','company']);expect(request.body.companyId).toBe('company');expect(request.headers['host']).toBe('example.test');expect(request.headers['origin']).toBe('https://example.test');expect(request.headers['x-erpx-context-company']).toBe('company');expect(request.headers['x-erpx-context-user']).toBe('reader');expect(request.headers['x-erpx-context-assignment']).toBe('assignment');expect(request.headers['x-erpx-files-plan-mode']).toBe('statements');}
 expect(captured.flatMap(request=>request.body.values as unknown[])).not.toContain(targetType);
 expect(prepare).toHaveBeenCalledTimes(3);expect(prepare.mock.calls[0]![0]).toMatch(/^SELECT\b/);expect(prepare.mock.calls[0]![0]).toContain('erpx_finance_field_payment_owned');expect(prepare.mock.calls[1]![0]).toContain('erpx_finance_field_journal_owned');expect(prepare.mock.calls[2]![0]).toContain('erpx_files_field_attachment_owned');
 for(const call of prepare.mock.calls)expect(call[0]).not.toMatch(/\b(?:INSERT|UPDATE|DELETE)\b/);
 expect(batch).toHaveBeenCalledTimes(3);for(const call of batch.mock.calls){expect(call[0]).toHaveLength(1);expect(call[0]![0]!.values).toEqual(['link','link','company']);}
 expect(exec).not.toHaveBeenCalled();
 for(const operation of [get,put,head,remove,list])expect(operation).not.toHaveBeenCalled();
});

it('returns verified buffered bytes and metadata without opening a second lazy storage body',async()=>{
 const bytes=new TextEncoder().encode('Verified owner bytes').buffer,uploaded=new Date(0),httpMetadata={contentType:'text/plain'},customMetadata={sha256:'verified-checksum'},range={offset:2,length:bytes.byteLength};
 const stored={key:'original-source',size:bytes.byteLength,etag:'checksum',httpEtag:'"checksum"',uploaded,httpMetadata,customMetadata,range,get body():ReadableStream<Uint8Array>{throw Error('UNUSED_STORAGE_BODY_OPENED');},async arrayBuffer(){throw Error('UNUSED_STORAGE_READ');},async text(){throw Error('UNUSED_STORAGE_READ');}};
 const result=bufferedAttachmentRead({object:stored,ownerRecord:'retained'},bytes);
 expect(result.ownerRecord).toBe('retained');expect(result.object).toMatchObject({key:'original-source',size:bytes.byteLength,etag:'checksum',httpEtag:'"checksum"',uploaded,httpMetadata,customMetadata,range});
 const copy=await result.object.arrayBuffer();expect(copy).toEqual(bytes);expect(copy).not.toBe(bytes);new Uint8Array(copy).fill(0);expect(await result.object.text()).toBe('Verified owner bytes');expect(await new Response(result.object.body).text()).toBe('Verified owner bytes');
});
