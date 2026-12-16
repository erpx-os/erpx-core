/** Temporary mapper differential, removed under retire.marketing.asset-writers. */
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {createServer} from 'node:http';
import {nativeWorkReadModel,readNativeAccountContext} from '../../../modules/identity-access/server/src/adapters/native-account-context';
async function main(){
 if(process.version!=='v26.11.1')throw Error('PINNED_NODE_REQUIRED');
 const input=JSON.parse(readFileSync(0,'utf8')) as {response:unknown;identity:{sessionId:string;userId:string;companyId:string};user:{name:string;email:string}};
 const h=new Headers({host:'acme.example.test'});
 // Lane735: nativeAccountReadModel is internal-only. Serve the recorded Rust
 // response from a loopback listener and read it through the prod entry point
 // readNativeAccountContext, which applies that same internal model.
 const server=createServer((_request,response)=>{response.writeHead(200,{'content-type':'application/json'});response.end(JSON.stringify(input.response));});
 try {
  await new Promise<void>((resolve,reject)=>{server.once('error',reject);server.listen(0,'127.0.0.1',resolve);});
  const address=server.address();if(!address||typeof address==='string')throw Error('ORACLE_LISTENER_FAILED');
  const config={privateBaseUrl:`http://127.0.0.1:${address.port}`,timeoutMs:5000,holdings:[{origin:'https://acme.example.test',holdingId:'h001',holdingSlug:'acme'}]};
  process.env.ERPX_NATIVE_FIELD_SERVICE_WORKSPACE_CONFIG=JSON.stringify(config);
  process.env.ERPX_NATIVE_ACCOUNT_SESSION_CONFIG??='{}';
  const session={session:{id:input.identity.sessionId},user:{id:input.identity.userId,name:input.user.name,email:input.user.email}};
  const {state,access}=await readNativeAccountContext(session as never,h,{kind:'holding',holdingSlug:'acme'},{companyId:input.identity.companyId},true);
  const work=nativeWorkReadModel(state,access);
  const fingerprint={actor:work.userId,assignment:work.assignmentId,role:work.role,authority:work.authority,company:work.companyId,branch:work.branchId,department:work.departmentId,operation:"marketing.asset.create",recordId:"marketing-content-fixture",input:{kind:"content",name:"Draft",configuration:{},preview:{}}};
  process.stdout.write(JSON.stringify({ok:true,role:work.role,revision:work.authority?.revision,assignmentVersion:work.authority?.assignmentVersion,hash:createHash("sha256").update(JSON.stringify(fingerprint)).digest("hex")}));
 }catch(error){const e=error as {code?:string;status?:number};process.stdout.write(JSON.stringify({ok:false,code:e.code??null,status:e.status??null}));}
 finally{server.close();}
}
main().catch(()=>{console.error('MARKETING_WORK_CONTEXT_ORACLE_FAILED');process.exitCode=1;});
