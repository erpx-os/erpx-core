import {holdingRoutingEnabled} from '@erpx/platform-contracts/holding-hosts';
import { constants,existsSync } from 'node:fs';
import { cp,mkdir,readFile,readdir,rm,writeFile,open,readlink,realpath,chmod } from 'node:fs/promises';
import { join,relative,resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { appDefinition } from '@erpx/platform-contracts/apps';
import { appRuntimeFingerprint,loadWorkspaceGraph } from '../testing/workspace-graph';
import { pinnedNode } from './app-task';
import { relocateStandaloneLinks, relocateCompilerDependencyAliases, artifactSymbolicLinks } from './standalone-links';
import { verifyAppArtifact } from './app-artifact-cache';
import { workspaceCopyInput } from './workspace-copy-input';
import { preparePdfAssets } from '../assets/prepare-pdf-assets';
import {uiModuleSelection,composeUiModules} from './ui-module-registration';
const root=resolve(import.meta.dirname,'../..');
const copyOptions={recursive:true,verbatimSymlinks:true,mode:constants.COPYFILE_FICLONE,filter:(path:string)=>workspaceCopyInput(root,path)};
async function files(directory:string):Promise<string[]>{
 const entries=await readdir(directory,{withFileTypes:true});
 return (await Promise.all(entries.map(async entry=>entry.isDirectory()?files(join(directory,entry.name)):entry.isFile()?[join(directory,entry.name)]:[]))).flat();
}
async function keyFor(id:string,bundler:string){
 const modules=await uiModuleSelection(root,id,process.env.ERPX_BUILD_UI_MODULES),baseRuntime=appRuntimeFingerprint(loadWorkspaceGraph(root,{runtimeOnly:true}),id),runtime=modules.enabled?createHash('sha256').update(baseRuntime).update(modules.fingerprint).digest('hex'):baseRuntime,hash=createHash('sha256').update('isolated-app-build/v2').update(holdingRoutingEnabled(process.env)?'holding-hosts':'product-hosts').update(runtime).update(bundler).update(process.env.NEXT_DEPLOYMENT_ID??'default-runtime-deployment');
 if(id==='apps')hash.update(modules.fingerprint).update(await readFile(join(root,'scripts/local/ui-module-registration.ts')));
 for(const name of ['scripts/local/app-task.ts','scripts/local/isolated-app-build.ts','scripts/local/standalone-links.ts','scripts/local/app-artifact-cache.ts','scripts/local/workspace-copy-input.ts'])hash.update(name).update(await readFile(join(root,name)));
 return {runtime,key:hash.digest('hex'),modules};
}
/** Isolated entrypoint: owns the explicit 3200-3299 port, answers /api/ready
 * from the native operator readiness loopback authority (preset origin wins,
 * otherwise spawn tools/erpx-operator-readiness), and proxies everything else
 * to the standalone server.js on an internal loopback port. No Next /api/ready
 * route remains, so importing server.js in-process would 404 readiness. */
export function isolatedEntrySource(id:string){
 const lines=[
  "import {spawn} from 'node:child_process';",
  "import {existsSync} from 'node:fs';",
  "import {createServer as createHttpServer,request as httpRequest} from 'node:http';",
  "import {connect as netConnect,createServer as createNetServer} from 'node:net';",
  "import {join,dirname} from 'node:path';",
  "import {createInterface} from 'node:readline';",
  "import {fileURLToPath} from 'node:url';",
  "const entryDir=dirname(fileURLToPath(import.meta.url));",
  "const port=Number(process.env.PORT);",
  "if(!Number.isInteger(port)||port<3200||port>3299)throw new Error('EXPLICIT_OWNED_APP_PORT_REQUIRED');",
  "await new Promise((done,reject)=>{const probe=createNetServer();probe.once('error',reject);probe.listen(port,'127.0.0.1',()=>probe.close(done));});",
  "process.env.HOSTNAME='127.0.0.1';",
  "process.env.ERPX_RESOURCE_ROOT??=join(entryDir,'../..');",
  "process.env.ERPX_REPOSITORY_ROOT??=process.env.ERPX_RESOURCE_ROOT;",
  `process.env.ERPX_APP_ID=${JSON.stringify(id)};`,
  "process.env.ERPX_APP_PORT=String(port);",
  "function validOrigin(value){try{const u=new URL(value);return u.protocol==='http:'&&u.hostname==='127.0.0.1'&&Number(u.port)>1023&&Number(u.port)<=65535&&u.pathname==='/';}catch{return false;}}",
  "let origin=validOrigin(process.env.ERPX_OPERATOR_READINESS_ORIGIN)?process.env.ERPX_OPERATOR_READINESS_ORIGIN:undefined;",
  "let readinessChild;",
  "const readinessBin=process.env.ERPX_OPERATOR_READINESS_BIN??join(process.env.ERPX_RESOURCE_ROOT,'tools','erpx-operator-readiness');",
  "function absolute(name){const value=process.env[name]??'';return value.startsWith('/');}",
  "if(!origin&&existsSync(readinessBin)&&absolute('ERPX_DATA_DIR')&&absolute('ERPX_DATABASE_MANIFEST')){",
  " readinessChild=spawn(readinessBin,[],{cwd:process.env.ERPX_RESOURCE_ROOT,env:process.env,stdio:['ignore','pipe','inherit']});",
  " origin=await new Promise((resolve,reject)=>{const lines=createInterface({input:readinessChild.stdout});const timer=setTimeout(()=>reject(new Error('OPERATOR_READINESS_START_TIMEOUT')),5000);lines.once('line',line=>{clearTimeout(timer);if(validOrigin(line))resolve(line);else reject(new Error('OPERATOR_READINESS_INVALID_ADDRESS'));});readinessChild.once('error',reject);readinessChild.once('exit',()=>reject(new Error('OPERATOR_READINESS_EXITED')));});",
  "}",
  "process.on('exit',()=>{try{readinessChild?.kill('SIGTERM');}catch{}});",
  "async function freePort(){return await new Promise((resolve,reject)=>{const probe=createNetServer();probe.once('error',reject);probe.listen(0,'127.0.0.1',()=>{const value=probe.address().port;probe.close(()=>resolve(value));});});}",
  "const internalPort=await freePort();",
  "const next=spawn(process.execPath,[join(entryDir,'server.js')],{cwd:entryDir,env:{...process.env,HOSTNAME:'127.0.0.1',PORT:String(internalPort)},stdio:'inherit'});",
  "for(const signal of ['SIGINT','SIGTERM'])process.on(signal,s=>{try{readinessChild?.kill(signal);}catch{}next.kill(signal);});",
  "next.on('exit',code=>{try{readinessChild?.kill('SIGTERM');}catch{}process.exit(code??1);});",
  "async function waitForNext(){for(let i=0;i<600;i++){if(next.exitCode!==null)return false;const ok=await new Promise(resolve=>{const socket=netConnect(internalPort,'127.0.0.1');socket.once('connect',()=>{socket.end();resolve(true);});socket.once('error',()=>resolve(false));});if(ok)return true;await new Promise(r=>setTimeout(r,100));}return false;}",
  "if(!await waitForNext()){try{next.kill('SIGTERM');}catch{}throw new Error('ENTRY_NEXT_NOT_LISTENING');}",
  "function proxy(target,req,res,ready){const headers={...req.headers};delete headers.host;delete headers.connection;if(ready){delete headers.cookie;delete headers['x-forwarded-host'];delete headers['x-forwarded-for'];}headers.host=target.host;const up=httpRequest({hostname:target.hostname,port:target.port,path:req.url,method:req.method,headers},upRes=>{res.writeHead(upRes.statusCode??502,upRes.headers);upRes.pipe(res);});up.once('error',()=>{if(ready&&!res.headersSent){res.writeHead(503,{'Cache-Control':'no-store','Content-Type':'application/json'});res.end(JSON.stringify({status:'unavailable'}));}else if(!res.headersSent){res.writeHead(502);res.end();}else res.destroy();});req.pipe(up);}",
  "const nativeTarget=origin?new URL(origin):undefined;",
  "const nextTarget=new URL('http://127.0.0.1:'+internalPort);",
  "createHttpServer((req,res)=>{const path=(req.url||'/').split('?')[0];if(path==='/api/ready'){if(!nativeTarget){if(req.method==='OPTIONS'){res.writeHead(204,{Allow:'GET, HEAD, OPTIONS'});res.end();}else if(req.method!=='GET'&&req.method!=='HEAD'){res.writeHead(405,{Allow:'GET, HEAD, OPTIONS'});res.end();}else{res.writeHead(503,{'Cache-Control':'no-store','Content-Type':'application/json'});res.end(req.method==='HEAD'?undefined:JSON.stringify({status:'unavailable'}));}return;}proxy(nativeTarget,req,res,true);return;}proxy(nextTarget,req,res,false);}).listen(port,'127.0.0.1');",
 ];
 return lines.join('\n')+'\n';
}
/** Build from a private source copy: Next may rewrite next-env and route types. */
export async function buildIsolatedApp(id:string,bundler='webpack',engineering?:{caseRoot:string;buildSource:string;nonce:string}){
 if(!['webpack','turbopack'].includes(bundler))throw new Error('UNKNOWN_APP_BUNDLER');
 if(engineering&&(id!=='service'||bundler!=='webpack'))throw new Error('ENGINEERING_SERVICE_WEBPACK_REQUIRED');
 const engineeringValidation=engineering?await import('../testing/engineering/immutable-app-vendor'):undefined;
 const engineeringBefore=engineering&&engineeringValidation?await engineeringValidation.validateImmutableAppVendor(root,engineering.caseRoot,resolve(engineering.buildSource),engineering.nonce):undefined;
 await preparePdfAssets();
 const app=appDefinition(id),identity=await keyFor(id,bundler),directory=join(root,'.scratch/dev/workspace-builds',id,identity.key),snapshot=engineering?resolve(engineering.buildSource):join(directory,'source');
 await mkdir(directory,{recursive:true,mode:0o700});const lock=join(directory,'build.lock');let handle;
 try{handle=await open(lock,'wx',0o600);}catch(error){if((error as NodeJS.ErrnoException).code!=='EEXIST')throw error;const owner=JSON.parse(await readFile(lock,'utf8'));if(owner.root!==root||owner.id!==id||owner.key!==identity.key)throw new Error('APP_BUILD_LOCK_IDENTITY_CHANGED');try{process.kill(owner.pid,0);throw new Error('APP_BUILD_ALREADY_RUNNING');}catch(error){if((error as NodeJS.ErrnoException).code!=='ESRCH')throw error;}await rm(lock);handle=await open(lock,'wx',0o600);}
 await handle.writeFile(JSON.stringify({root,id,key:identity.key,pid:process.pid})+'\n');await handle.close();
 let child:ReturnType<typeof Bun.spawn>|undefined,interrupted=false;const stop=(signal:'SIGINT'|'SIGTERM')=>{interrupted=true;child?.kill(signal);};const onInt=()=>stop('SIGINT'),onTerm=()=>stop('SIGTERM');process.on('SIGINT',onInt);process.on('SIGTERM',onTerm);
 try{
  const output=join(root,app.directory,'.build'),receiptPath=join(output,'artifact.json');
  if(!engineering&&existsSync(receiptPath)){
   let receipt;try{receipt=JSON.parse(await readFile(receiptPath,'utf8'));}catch{/* A damaged receipt is a cache miss. */}
   if(receipt?.schema==='erpx-app-artifact/v2'&&receipt.app===id&&receipt.buildFingerprint===identity.key&&receipt.acceptance===false&&await verifyAppArtifact(output,receipt)){
    console.log(`APP_BUILD_CACHE_HIT:${id}:${identity.key.slice(0,12)}`);return;
   }
  }
  if(!engineering){
   await rm(snapshot,{recursive:true,force:true});await mkdir(snapshot,{recursive:true});
   const inputs=[app.directory,'modules','products','platform','public','scripts','fixtures','migrations','tests/support','tests/catalogue','tests/config','ops/macos','package.json','bun.lock','tsconfig.base.json','tsconfig.json','next.config.ts','next-env.d.ts','postcss.config.mjs','node_modules'];
   for(const name of inputs)if(existsSync(join(root,name)))await cp(join(root,name),join(snapshot,name),copyOptions);
  }
  if(interrupted)throw new Error("APP_BUILD_INTERRUPTED");
  if((await keyFor(id,bundler)).key!==identity.key)throw new Error("APP_SOURCE_CHANGED_DURING_SNAPSHOT");
  await composeUiModules(root,snapshot,identity.modules.enabled);
  const deploymentId=process.env.NEXT_DEPLOYMENT_ID??`app-${id}-${identity.runtime.slice(0,16)}`;
  await writeFile(join(snapshot,'platform/catalogue/src/release-artifact.json'),JSON.stringify({softwareVersion:deploymentId})+'\n');
  // Pass compiler/network trust inputs explicitly. Installed DB, auth and
  // provider credentials never become ambient inputs to an app build.
  const compilerKeys=new Set(['ERPX_HOLDING_ROUTING','ERPX_ENVIRONMENT','ERPX_PRODUCT_ENVIRONMENT','PATH','HOME','TMPDIR','TMP','TEMP','LANG','LC_ALL','TZ','CI','HTTP_PROXY','HTTPS_PROXY','NO_PROXY','http_proxy','https_proxy','no_proxy','NODE_EXTRA_CA_CERTS','SSL_CERT_FILE','SSL_CERT_DIR','TERM','TERM_PROGRAM','NEXT_TELEMETRY_DISABLED','CODEX_CI','CODEX_SHELL','CODEX_THREAD_ID']);
  const environment={...Object.fromEntries(Object.entries(process.env).filter(([name])=>compilerKeys.has(name)||name.startsWith('NEXT_PUBLIC_'))),NODE_ENV:'production',NODE_OPTIONS:'--max-old-space-size=8192',NEXT_DEPLOYMENT_ID:deploymentId,ERPX_BUILD_DIR:'.build',ERPX_APP_ID:id,ERPX_REPOSITORY_ROOT:snapshot,ERPX_RELEASE_NO_WEBPACK_CACHE:'1',ERPX_NODE_BIN:pinnedNode()};
  let attempts=0,passed=false;
  while(!passed&&attempts<2){
   attempts++;
   if(interrupted)throw new Error('APP_BUILD_INTERRUPTED');
   child=Bun.spawn([pinnedNode(),join(snapshot,'node_modules/next/dist/bin/next'),'build',join(snapshot,app.directory),`--${bundler}`],{cwd:snapshot,env:environment,stdin:'ignore',stdout:'inherit',stderr:'inherit'});
   passed=await child.exited===0;
   if(!passed&&attempts===1&&!interrupted)console.warn('Retrying the isolated compiler once; no artifact or application request has been published.');
  }
  if(!passed||interrupted)throw new Error(`ISOLATED_APP_BUILD_FAILED:${id}`);
  const current=await keyFor(id,bundler);if(current.key!==identity.key)throw new Error('APP_RUNTIME_SOURCE_CHANGED_DURING_BUILD');
  if(engineering&&engineeringValidation){const after=await engineeringValidation.validateImmutableAppVendor(root,engineering.caseRoot,snapshot,engineering.nonce);if(JSON.stringify(after)!==JSON.stringify(engineeringBefore))throw new Error('ENGINEERING_VENDOR_CHANGED_DURING_BUILD');}
  const compiled=join(snapshot,app.directory,'.build');if(!existsSync(join(compiled,'standalone',app.directory,'server.js')))throw new Error('APP_STANDALONE_ARTIFACT_REQUIRED');
  await rm(output,{recursive:true,force:true});await cp(compiled,output,{recursive:true,verbatimSymlinks:true,mode:constants.COPYFILE_FICLONE,filter:path=>{const name=relative(compiled,path);return name!=='cache'&&!name.startsWith('cache/');}});
  const standalone=join(output,'standalone'),standaloneApp=join(standalone,app.directory);
  await relocateStandaloneLinks(join(compiled,'standalone'),standalone);
  await relocateCompilerDependencyAliases(compiled,output,join(snapshot,'node_modules'));
  await cp(join(snapshot,'public'),join(standaloneApp,'public'),{recursive:true,mode:constants.COPYFILE_FICLONE});
  await cp(join(snapshot,'public'),join(standalone,'public'),{recursive:true,mode:constants.COPYFILE_FICLONE});
  await cp(join(snapshot,'migrations/postgres'),join(standalone,'migrations/postgres'),{recursive:true,mode:constants.COPYFILE_FICLONE});
  const readinessSource=[join(resolve(process.env.CARGO_TARGET_DIR??join(root,'target')),'release/erpx-operator-readiness'),join(root,'target/release/erpx-operator-readiness'),join(root,'target/debug/erpx-operator-readiness')].find(candidate=>existsSync(candidate));
  if(readinessSource){await mkdir(join(standalone,'tools'),{recursive:true,mode:0o755});await cp(readinessSource,join(standalone,'tools/erpx-operator-readiness'),{mode:constants.COPYFILE_FICLONE});await chmod(join(standalone,'tools/erpx-operator-readiness'),0o755);}
  const extractor=await Bun.build({entrypoints:[join(snapshot,'scripts/legal/extract_docx.mjs')],outdir:join(standalone,'scripts/legal'),target:'node',format:'esm',naming:'extract_docx.mjs',env:'disable',define:{'process.env.NODE_ENV':JSON.stringify('production')}});
  if(!extractor.success)throw new Error('APP_LEGAL_EXTRACTOR_BUILD_FAILED');
  await writeFile(join(standaloneApp,'entry.mjs'),isolatedEntrySource(id));
  await cp(join(compiled,'static'),join(standaloneApp,'.build/static'),{recursive:true,mode:constants.COPYFILE_FICLONE});
  const links:Record<string,string>={};
  for(const path of await artifactSymbolicLinks(output)){
   if(!(await realpath(path)).startsWith(output+'/'))throw new Error('APP_ARTIFACT_EXTERNAL_LINK');links[relative(output,path)]=await readlink(path);
  }
  const hashes:Record<string,string>={};for(const file of(await files(output)).sort())hashes[relative(output,file)]=createHash('sha256').update(await readFile(file)).digest('hex');
  await writeFile(receiptPath,JSON.stringify({schema:'erpx-app-artifact/v2',app:id,runtimeFingerprint:identity.runtime,buildFingerprint:identity.key,node:'26.11.1',bun:'1.4.3',bundler,attempts,acceptance:false,entry:`standalone/${app.directory}/entry.mjs`,softwareVersion:deploymentId,resources:"standalone",files:hashes,links},null,2)+'\n',{mode:0o600});
  console.log(`APP_BUILD_COMPLETE:${id}:${identity.key.slice(0,12)}`);
 }finally{process.off('SIGINT',onInt);process.off('SIGTERM',onTerm);await rm(lock,{force:true});}
}
