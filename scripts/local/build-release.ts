import { cp,mkdir,readFile,writeFile,symlink,rm,readdir,realpath,chmod,readlink } from 'node:fs/promises';
import { constants, existsSync } from 'node:fs';
import { join,resolve,relative,dirname } from 'node:path';
import { createHash } from 'node:crypto';
import { runtimeSourceFingerprint } from './source-fingerprint';
import { relocateStandaloneLinks } from './standalone-links';
import { copyWorkspaceSnapshot, workspaceCopyInput } from './workspace-copy-input';
import { appDefinition } from '@erpx/platform-contracts/apps';
import { composeUiModules, uiModuleSelection } from './ui-module-registration';

const root=process.cwd(), id=new Date().toISOString().replace(/[:.]/g,'-');
const sourceFingerprint=await runtimeSourceFingerprint(root);
const work=join(root,'.runtime/build',id),release=join(root,'.runtime/releases',id);
const node=resolve(process.env.ERPX_NODE_BIN??'.runtime/node/node-v26.11.1-darwin-arm64/bin/node');
if(Bun.spawnSync([node,'--version']).stdout.toString().trim()!=='v26.11.1')throw new Error('NODE_26_11_1_REQUIRED');
const acceptanceCheck=Bun.spawn([process.execPath,join(root,'scripts/docs/generate-capability-matrix.ts'),'--check'],{cwd:root,stdout:'inherit',stderr:'inherit'});
if(await acceptanceCheck.exited!==0)throw new Error('BUSINESS_ACCEPTANCE_SNAPSHOT_STALE');
const hospitalityCheck=Bun.spawn([process.execPath,join(root,'scripts/docs/generate-hospitality-evidence.ts'),'--check'],{cwd:root,stdout:'inherit',stderr:'inherit'});
if(await hospitalityCheck.exited!==0)throw new Error('HOSPITALITY_EVIDENCE_SNAPSHOT_STALE');
await mkdir(work,{recursive:true});await mkdir(release,{recursive:true});
for(const name of ['src','apps','packages','modules','products','platform','public','scripts','fixtures','tests/support','tests/catalogue','tests/config','migrations/postgres','docs','.github','ops/macos/clamav','ops/macos/install-attachment-runtime.py','ops/macos/attachment-rollout.md','ops/macos/erpxctl.py','ops/macos/offsite.py','ops/macos/recovery_status.py','package.json','bun.lock','next.config.ts','tsconfig.json','tsconfig.base.json','next-env.d.ts','postcss.config.mjs','Cargo.toml','Cargo.lock','rust-toolchain.toml','LICENSE','NOTICE','LICENSING.md','CONTRIBUTING.md','SECURITY.md','CODE_OF_CONDUCT.md','GOVERNANCE.md'])if(existsSync(join(root,name)))await copyWorkspaceSnapshot(join(root,name),join(work,name),path=>workspaceCopyInput(root,path));
await cp(await realpath(join(root,'node_modules')),join(work,'node_modules'),{recursive:true,mode:constants.COPYFILE_FICLONE});
for(const entry of await readdir(join(work,'node_modules/@erpx'),{withFileTypes:true})){if(!entry.isSymbolicLink())continue;const link=join(work,'node_modules/@erpx',entry.name),target=resolve(dirname(link),await readlink(link));if(target.startsWith(root+'/')){await rm(link);await symlink(join(work,relative(root,target)),link);}}
// Identify the actual compiled source, including uncommitted changes. Never use
// a branch label or package version as evidence that two releases are identical.
if(await runtimeSourceFingerprint(work)!==sourceFingerprint||await runtimeSourceFingerprint(root)!==sourceFingerprint)
  throw new Error('RELEASE_SOURCE_CHANGED_DURING_COPY');
const softwareVersion=`release-${sourceFingerprint}`;
const appDirectory=appDefinition('apps').directory;
const uiModules=await uiModuleSelection(root,'apps',process.env.ERPX_BUILD_UI_MODULES);
await composeUiModules(root,work,uiModules.enabled);
await writeFile(join(work,'platform/catalogue/src/release-artifact.json'),JSON.stringify({softwareVersion})+'\n');
// No development .env, database, fixture state or secrets enter the build tree.
const inheritedNodeOptions=process.env.NODE_OPTIONS??'';
const nodeOptions=/(?:^|\s)--max-old-space-size(?:=|\s+)\d+/.test(inheritedNodeOptions)
  ? inheritedNodeOptions
  : `${inheritedNodeOptions} --max-old-space-size=8192`.trim();
const compilerKeys=new Set(['ERPX_HOLDING_ROUTING','ERPX_ENVIRONMENT','ERPX_PRODUCT_ENVIRONMENT','PATH','HOME','TMPDIR','TMP','TEMP','LANG','LC_ALL','TZ','CI','HTTP_PROXY','HTTPS_PROXY','NO_PROXY','http_proxy','https_proxy','no_proxy','NODE_EXTRA_CA_CERTS','SSL_CERT_FILE','SSL_CERT_DIR','TERM','TERM_PROGRAM','NEXT_TELEMETRY_DISABLED','CODEX_CI','CODEX_SHELL','CODEX_THREAD_ID']);
const buildEnvironment={...Object.fromEntries(Object.entries(process.env).filter(([name])=>compilerKeys.has(name)||name.startsWith('NEXT_PUBLIC_'))),NODE_ENV:'production',NODE_OPTIONS:nodeOptions,NEXT_DEPLOYMENT_ID:softwareVersion,ERPX_BUILD_DIR:'.build',ERPX_APP_ID:'apps',ERPX_REPOSITORY_ROOT:work,ERPX_RELEASE_NO_WEBPACK_CACHE:'1',ERPX_NODE_BIN:node};
const child=Bun.spawn([node,join(work,'node_modules/next/dist/bin/next'),'build',join(work,appDirectory),'--webpack'],{cwd:work,stdout:'inherit',stderr:'inherit',env:buildEnvironment});
if(await child.exited!==0)throw new Error('NEXT_BUILD_FAILED');
const compiled=join(work,appDirectory,'.build'),standaloneRoot=join(compiled,'standalone'),standaloneApp=join(standaloneRoot,appDirectory);
if(!existsSync(join(standaloneApp,'server.js')))throw new Error('RELEASE_STANDALONE_ARTIFACT_REQUIRED');
await cp(standaloneRoot,release,{recursive:true,mode:constants.COPYFILE_FICLONE});
await relocateStandaloneLinks(standaloneRoot,release);
await cp(join(work,'public'),join(release,appDirectory,'public'),{recursive:true,mode:constants.COPYFILE_FICLONE});
await cp(join(work,'public'),join(release,'public'),{recursive:true,mode:constants.COPYFILE_FICLONE});
await cp(join(compiled,'static'),join(release,appDirectory,'.build/static'),{recursive:true,mode:constants.COPYFILE_FICLONE});
await cp(join(work,'migrations/postgres'),join(release,'migrations/postgres'),{recursive:true});
await mkdir(join(release,'ops/macos'),{recursive:true});
await cp(join(work,'ops/macos/clamav'),join(release,'ops/macos/clamav'),{recursive:true});
await cp(join(work,'ops/macos/install-attachment-runtime.py'),join(release,'ops/macos/install-attachment-runtime.py'));
await cp(join(work,'ops/macos/attachment-rollout.md'),join(release,'ops/macos/attachment-rollout.md'));
for(const name of ['erpxctl.py','offsite.py','recovery_status.py'])await cp(join(work,'ops/macos',name),join(release,'ops/macos',name));
// Only the compiled DOCX extractor enters the release. The Python conformance
// oracle and its setup tooling remain development-only under tests/scripts.
// Disabled unless the isolated booking launcher attests an exact fictional cohort.
await mkdir(join(release,'tools'),{recursive:true});
const readiness = Bun.spawn(['python3',join(root,'scripts/local/workspace_build.py'),'--','cargo','build','--locked','--release','-p','erpx-platform-runtime-server','--bin','erpx-operator-readiness'],{
  cwd:root,stdout:'inherit',stderr:'inherit',
});
if(await readiness.exited!==0)throw new Error('OPERATOR_READINESS_BUILD_FAILED');
await cp(join(resolve(process.env.CARGO_TARGET_DIR??'target'),'release','erpx-operator-readiness'),
  join(release,'tools','erpx-operator-readiness'));
await chmod(join(release,'tools','erpx-operator-readiness'),0o755);
// Candidate release entrypoint: direct `node entry.mjs` (and the web role in
// launch.ts) must answer /api/ready from the native loopback authority, not
// from a Next route that no longer exists. The wrapper reuses a preset
// ERPX_OPERATOR_READINESS_ORIGIN (launch.ts / browser harness own the spawn
// there), otherwise spawns tools/erpx-operator-readiness itself. Everything
// else streams to the standalone server.js on an internal loopback port.
// The native binary stays loopback-only on an ephemeral port; only the
// public ready envelope crosses this ingress, with no cookie forwarding.
const entrySource = [
  "import {spawn} from 'node:child_process';",
  "import {existsSync} from 'node:fs';",
  "import {createServer as createHttpServer,request as httpRequest} from 'node:http';",
  "import {connect as netConnect,createServer as createNetServer} from 'node:net';",
  "import {join,dirname} from 'node:path';",
  "import {createInterface} from 'node:readline';",
  "import {fileURLToPath} from 'node:url';",
  "const root=dirname(fileURLToPath(import.meta.url));",
  "process.env.ERPX_RESOURCE_ROOT??=root;",
  "process.env.ERPX_REPOSITORY_ROOT??=process.env.ERPX_RESOURCE_ROOT;",
  "const host=process.env.HOSTNAME||'127.0.0.1';",
  "const port=Number(process.env.PORT||3000);",
  "if(!Number.isInteger(port)||port<1024||port>65535)throw new Error('INVALID_ENTRY_PORT');",
  "function validOrigin(value){try{const u=new URL(value);return u.protocol==='http:'&&u.hostname==='127.0.0.1'&&Number(u.port)>1023&&Number(u.port)<=65535&&u.pathname==='/';}catch{return false;}}",
  "let origin=validOrigin(process.env.ERPX_OPERATOR_READINESS_ORIGIN)?process.env.ERPX_OPERATOR_READINESS_ORIGIN:undefined;",
  "let readinessChild;",
  "const readinessBin=join(root,'tools','erpx-operator-readiness');",
  "function absolute(name){const value=process.env[name]??'';return value.startsWith('/');}",
  "if(!origin&&existsSync(readinessBin)&&absolute('ERPX_DATA_DIR')&&absolute('ERPX_DATABASE_MANIFEST')){",
  " readinessChild=spawn(readinessBin,[],{cwd:root,env:process.env,stdio:['ignore','pipe','inherit']});",
  " origin=await new Promise((resolve,reject)=>{const lines=createInterface({input:readinessChild.stdout});const timer=setTimeout(()=>reject(new Error('OPERATOR_READINESS_START_TIMEOUT')),5000);lines.once('line',line=>{clearTimeout(timer);if(validOrigin(line))resolve(line);else reject(new Error('OPERATOR_READINESS_INVALID_ADDRESS'));});readinessChild.once('error',reject);readinessChild.once('exit',()=>reject(new Error('OPERATOR_READINESS_EXITED')));});",
  "}",
  "process.on('exit',()=>{try{readinessChild?.kill('SIGTERM');}catch{}});",
  "async function freePort(){return await new Promise((resolve,reject)=>{const probe=createNetServer();probe.once('error',reject);probe.listen(0,'127.0.0.1',()=>{const value=probe.address().port;probe.close(()=>resolve(value));});});}",
  "const internalPort=await freePort();",
  "const next=spawn(process.execPath,[join(root,'"+appDirectory+"/server.js')],{cwd:join(root,'"+appDirectory+"'),env:{...process.env,HOSTNAME:'127.0.0.1',PORT:String(internalPort)},stdio:'inherit'});",
  "for(const signal of ['SIGINT','SIGTERM'])process.on(signal,s=>{try{readinessChild?.kill(signal);}catch{}next.kill(signal);});",
  "next.on('exit',code=>{try{readinessChild?.kill('SIGTERM');}catch{}process.exit(code??1);});",
  "async function waitForNext(){for(let i=0;i<600;i++){if(next.exitCode!==null)return false;const ok=await new Promise(resolve=>{const socket=netConnect(internalPort,'127.0.0.1');socket.once('connect',()=>{socket.end();resolve(true);});socket.once('error',()=>resolve(false));});if(ok)return true;await new Promise(r=>setTimeout(r,100));}return false;}",
  "if(!await waitForNext()){try{next.kill('SIGTERM');}catch{}throw new Error('ENTRY_NEXT_NOT_LISTENING');}",
  "function proxy(target,req,res,ready){const headers={...req.headers};delete headers.host;delete headers.connection;if(ready){delete headers.cookie;delete headers['x-forwarded-host'];delete headers['x-forwarded-for'];}headers.host=target.host;const up=httpRequest({hostname:target.hostname,port:target.port,path:req.url,method:req.method,headers},upRes=>{res.writeHead(upRes.statusCode??502,upRes.headers);upRes.pipe(res);});up.once('error',()=>{if(ready&&!res.headersSent){res.writeHead(503,{'Cache-Control':'no-store','Content-Type':'application/json'});res.end(JSON.stringify({status:'unavailable'}));}else if(!res.headersSent){res.writeHead(502);res.end();}else res.destroy();});req.pipe(up);}",
  "const nativeTarget=origin?new URL(origin):undefined;",
  "const nextTarget=new URL('http://127.0.0.1:'+internalPort);",
  "createHttpServer((req,res)=>{const path=(req.url||'/').split('?')[0];if(path==='/api/ready'){if(!nativeTarget){if(req.method==='OPTIONS'){res.writeHead(204,{Allow:'GET, HEAD, OPTIONS'});res.end();}else if(req.method!=='GET'&&req.method!=='HEAD'){res.writeHead(405,{Allow:'GET, HEAD, OPTIONS'});res.end();}else{res.writeHead(503,{'Cache-Control':'no-store','Content-Type':'application/json'});res.end(req.method==='HEAD'?undefined:JSON.stringify({status:'unavailable'}));}return;}proxy(nativeTarget,req,res,true);return;}proxy(nextTarget,req,res,false);}).listen(port,host);",
].join('\n');
await writeFile(join(release,'entry.mjs'),entrySource+'\n');
await cp(join(work,'scripts/local/pms-provider-fixture.mjs'),join(release,'tools/pms-provider-fixture.mjs'));
const productionDefines={'process.env.NODE_ENV':JSON.stringify('production')};
const extraction=await Bun.build({entrypoints:[join(work,'scripts/legal/extract_docx.mjs')],outdir:join(release,'scripts/legal'),target:'node',format:'esm',naming:'extract_docx.mjs',env:'disable',define:productionDefines});
if(!extraction.success)throw new Error('LEGAL_EXTRACTOR_BUILD_FAILED');
const tools=['jobs','launch','provision','bootstrap-admin','bootstrap-staging-admin','doctor','minio-snapshot','migrate-files-to-minio','reconcile-attachments'];
const bundle=await Bun.build({entrypoints:tools.map(name=>join(work,'scripts/local',`${name}.ts`)),outdir:join(release,'tools'),target:'node',format:'esm',conditions:['react-server','production'],external:['pg'],naming:'[name].mjs',env:'disable',define:productionDefines,
  // Bun defaults NODE_ENV to development without minification. Deployed tools
  // must compile the same production gates as Next's standalone web runtime.
  // Mirror Next's server-layer resolution for permission helpers used by jobs.
  plugins:[{name:'next-server-navigation',setup(build){build.onResolve({filter:/^next\/navigation$/},()=>({path:join(work,'node_modules/next/dist/client/components/navigation.react-server.js')}));}},{name:'release-artifact-snapshot',setup(build){build.onResolve({filter:/^@erpx\/platform-catalogue\/release-artifact\.json$/},()=>({path:join(work,'platform/catalogue/src/release-artifact.json')}));}}],
});
if(!bundle.success)throw new Error(bundle.logs.map(log=>log.message).join('\n'));
const schemaHash=createHash('sha256');
for(const track of (await readdir(join(work,'migrations/postgres'))).sort()) for(const file of (await readdir(join(work,'migrations/postgres',track))).filter(f=>f.endsWith('.sql')).sort())
  schemaHash.update(track+'/'+file).update(await readFile(join(work,'migrations/postgres',track,file)));
const attachmentRuntime=JSON.parse(await readFile(join(work,'ops/macos/clamav/runtime-versions.json'),'utf8'));
const artifacts:Record<string,string>={};
for(const file of (await readdir(release,{recursive:true,withFileTypes:true})).filter(entry=>entry.isFile()).map(entry=>join(entry.parentPath,entry.name)).sort())
  artifacts[relative(release,file)]=createHash('sha256').update(await readFile(file)).digest('hex');
const artifactManifest=JSON.stringify(artifacts,null,2)+'\n';
await writeFile(join(release,'release-files.json'),artifactManifest);
const manifest={id,softwareVersion,sourceFingerprint,deploymentId:softwareVersion,node:'26.11.1',postgres:'18.6',attachmentRuntime,createdAt:new Date().toISOString(),schemaSha256:schemaHash.digest('hex'),lockfileSha256:createHash('sha256').update(await readFile(join(work,'bun.lock'))).digest('hex'),fileManifestSha256:createHash('sha256').update(artifactManifest).digest('hex')};
await writeFile(join(release,'release.json'),JSON.stringify(manifest,null,2));
await rm(join(root,'.runtime/releases/latest'),{force:true});await symlink(release,join(root,'.runtime/releases/latest'));
// Remove only this build's completed workspace. Releases may still be referenced
// by running verification, retained evidence or rollback requirements.
await rm(work,{recursive:true,force:true});
console.log(`Release: ${release}`);
