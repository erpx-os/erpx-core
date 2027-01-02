import {spawn} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import { mkdtemp, mkdir, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createServer, request, type ClientRequest, type IncomingMessage } from 'node:http';
import { connect, type Socket } from 'node:net';
import { expect, it } from 'vitest';
import { appDefinition, appIds } from '@erpx/platform-contracts/apps';
import { activeHoldingHosts } from '@erpx/platform-runtime-ui/lib/holding-hosts';
import { consoleWorkspaceCutoverBlockers } from '../../../scripts/local/console-workspace-cutover';
import { directHoldingResourceRoute } from '../../../scripts/local/native-cutover-routes';
import { startWorkspaceGateway, developmentApplicationBudget, developmentApplicationBundler } from '../../../scripts/local/workspace-gateway-runtime';

it('bounds the qualified contributor compiler without changing public or other application settings',()=>{
 const contributor:NodeJS.ProcessEnv={NODE_ENV:'development',NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE:'container-localhost'};
 for(const id of ['account','apps','service']){
  expect(developmentApplicationBundler(id,'turbopack',contributor)).toBe('webpack');
  expect(developmentApplicationBundler(id,'turbopack',{NODE_ENV:'development'})).toBe('turbopack');
 }
 expect(developmentApplicationBundler('service','turbopack',{...contributor,NODE_ENV:'production'})).toBe('turbopack');
 expect(developmentApplicationBundler('finance','turbopack',contributor)).toBe('turbopack');
 expect(developmentApplicationBundler('service','webpack',{NODE_ENV:'development'})).toBe('webpack');
 expect(()=>developmentApplicationBundler('service','unknown',contributor)).toThrow('INVALID_APP_BUNDLER');
});
it('validates local process budgets without silently increasing resource limits',()=>{
 expect(developmentApplicationBudget(4,undefined)).toBe(4);expect(developmentApplicationBudget(4,'6')).toBe(6);
 for(const value of ['', '0','13','04','6.0','+6',' 6','NaN'])expect(()=>developmentApplicationBudget(4,value)).toThrow('INVALID_DEVELOPMENT_APP_BUDGET');
 for(const value of [0,13,1.5])expect(()=>developmentApplicationBudget(value,'6')).toThrow('INVALID_WORKSPACE_SETTINGS');
});
const pause = (ms: number) => new Promise(done => setTimeout(done, ms));
it('requires every app mapping and the exact development environment before Console retirement without requiring Commercial enforcement', () => {
  const environment = { ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_PUBLIC_ORIGIN: 'https://console-dev-erpx.jesadakorn.com', ERPX_PRODUCT_ROUTING: 'enabled', ERPX_PRODUCT_SSO: 'enabled' };
  expect(consoleWorkspaceCutoverBlockers(appIds, environment)).toEqual([]);
  const partial = consoleWorkspaceCutoverBlockers(['account', 'apps', 'learn', 'admin'], environment);
  expect(partial).toHaveLength(17);
  expect(partial).toContain('Application still uses compatibility mapping: people');
  expect(consoleWorkspaceCutoverBlockers([...appIds, 'compat'], environment)).toContain('Unknown application mapping: compat');
  expect(consoleWorkspaceCutoverBlockers([...appIds, 'apps'], environment)).toContain('Duplicate active application mappings');
  for (const patch of [{ ERPX_ENVIRONMENT: 'production' }, { ERPX_PRODUCT_ENVIRONMENT: 'production' }, { ERPX_PUBLIC_ORIGIN: 'https://foreign.invalid' }, { ERPX_PUBLIC_ORIGIN: 'https://console-dev-erpx.jesadakorn.com/other' }, { ERPX_PRODUCT_ROUTING: 'disabled' }, { ERPX_PRODUCT_SSO: 'disabled' }])
    expect(consoleWorkspaceCutoverBlockers(appIds, { ...environment, ...patch }).length).toBeGreaterThan(0);
});
it('refuses premature public Console cutover before writing leases or touching the live gateway listener', async () => {
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-cutover-')));
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    await expect(startWorkspaceGateway({ root, node: process.execPath, port: 3100,
      environment: { NODE_ENV: 'development', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_PUBLIC_ORIGIN: 'https://console-dev-erpx.jesadakorn.com', ERPX_PRODUCT_ROUTING: 'enabled', ERPX_PRODUCT_SSO: 'enabled', ERPX_CONSOLE_RETIRED: 'enabled' },
      settings: () => ({ version: 1, activeApps: ['account', 'apps', 'learn', 'admin'], maxApps: 4, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }),
    })).rejects.toThrow('DEVELOPMENT_CONSOLE_CUTOVER_NOT_READY');
    await expect(readFile(join(root, '.scratch/dev/apps/leases.json'))).rejects.toMatchObject({ code: 'ENOENT' });
  } finally { await rm(root, { recursive: true, force: true }); }
});
async function free(port: number) {
  await new Promise<void>((done, reject) => {
    const socket = connect(port, '127.0.0.1');
    socket.once('connect', () => { socket.destroy(); reject(new Error('SUPERVISOR_TEST_PORT_OCCUPIED:' + port)); });
    socket.once('error', () => { socket.destroy(); done(); });
  });
}
function get(port: number, host: string, path = '/', headers: Record<string, string> = {}) {
  return new Promise<{ status: number; body: string }>((done, reject) => {
    const req = request({ host: '127.0.0.1', port, path, headers: { ...headers, Host: host }, agent: false }, res => {
      let body = ''; res.on('data', chunk => body += chunk); res.once('end', () => done({ status: res.statusCode!, body }));
    }); req.once('error', reject); req.end();
  });
}
async function stream(host: string) {
  return new Promise<{ req: ClientRequest; res: IncomingMessage }>((done, reject) => {
    const req = request({ host: '127.0.0.1', port: 3104, path: '/stream', headers: { Host: host }, agent: false }, res => {
      res.once('data', () => { res.resume(); done({ req, res }); });
    }); req.once('error', reject); req.end();
  });
}
async function upgradeEcho(host: string) {
  const head=Buffer.from([0,255,1,2]),tail=Buffer.from([3,128,5]),expected=Buffer.concat([head,tail]);
  return await new Promise<{headers:string;body:Buffer}>((done,reject)=>{
    const socket=connect(3104,'127.0.0.1');let bytes=Buffer.alloc(0),finished=false;
    const timeout=setTimeout(()=>finish(new Error('UPGRADE_ECHO_TIMEOUT')),5000);
    function finish(error?:Error,result?:{headers:string;body:Buffer}){if(finished)return;finished=true;clearTimeout(timeout);socket.destroy();if(error)reject(error);else done(result!);}
    socket.once('error',error=>finish(error));
    socket.once('connect',()=>{socket.write(Buffer.concat([Buffer.from(`GET /socket HTTP/1.1\r\nHost: ${host}\r\nOrigin: https://${host}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: ${Buffer.from('the sample nonce').toString('base64')}\r\nSec-WebSocket-Version: 13\r\n\r\n`),head]));setTimeout(()=>{if(!finished)socket.write(tail);},20);});
    socket.on('data',chunk=>{bytes=Buffer.concat([bytes,typeof chunk==='string'?Buffer.from(chunk):chunk]);const end=bytes.indexOf('\r\n\r\n');if(end>=0&&bytes.length-end-4>=expected.length)finish(undefined,{headers:bytes.subarray(0,end).toString(),body:bytes.subarray(end+4)});});
  });
}

async function prewarmHost(host: string, id: string, options: {profile?:string;nodeEnv?:'development'|'production'|'test';path?:string} = {}) {
  return await new Promise<{code:number|null;stdout:string;stderr:string}>((done,reject)=>{
    const child=spawn(process.execPath,[fileURLToPath(new URL('../../../scripts/local/prewarm-apps.mjs',import.meta.url))],{stdio:['pipe','pipe','pipe'],env:{...process.env,NODE_ENV:options.nodeEnv??process.env.NODE_ENV,NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE:options.profile}});
    let stdout='',stderr='';const timeout=setTimeout(()=>{child.kill('SIGTERM');reject(Error('PREWARM_FIXTURE_TIMEOUT'));},5000);
    child.stdout.on('data',chunk=>stdout+=chunk);child.stderr.on('data',chunk=>stderr+=chunk);
    child.once('error',error=>{clearTimeout(timeout);reject(error);});
    child.once('close',code=>{clearTimeout(timeout);done({code,stdout,stderr});});
    child.stdin.end(JSON.stringify({version:1,port:3104,token:null,apps:[{id,host,...(options.path?{path:options.path}:{})}]}));
  });
}

it('launches the stable Apps host and process identity from its launcher directory',async()=>{
  for(const port of [3104,3292])await free(port);
  const root=await realpath(await mkdtemp(join(tmpdir(),'erpx-launcher-')));
  let gateway:Awaited<ReturnType<typeof startWorkspaceGateway>>|undefined;
  try {
    await mkdir(join(root,'node_modules/next/dist/bin'),{recursive:true});await mkdir(join(root,'apps/launcher'),{recursive:true});
    await writeFile(join(root,'package.json'),JSON.stringify({name:'erpx'}));
    await writeFile(join(root,'node_modules/next/package.json'),JSON.stringify({name:'next',type:'commonjs'}));
    await writeFile(join(root,'node_modules/next/dist/bin/next'),`const{createServer}=require('node:http'),{join}=require('node:path'),{existsSync}=require('node:fs');if(process.env.ERPX_APP_ID!=='apps'||process.argv[3]!==join(process.cwd(),'apps/launcher')||!existsSync(process.argv[3]))process.exit(2);createServer((req,res)=>{res.setHeader('X-ERPX-App','apps');res.end('apps');}).listen(Number(process.env.ERPX_APP_PORT),'127.0.0.1');`);
    gateway=await startWorkspaceGateway({root,node:process.execPath,port:3104,preview:false,fallback:null,appPorts:new Map([['apps',3292]]),environment:{NODE_ENV:'development',PATH:process.env.PATH},settings:()=>({version:1,activeApps:['apps'],maxApps:1,idleMinutes:10,bundlers:{},defaultBundler:'turbopack'})});
    // Rejection precedes both application startup and compatibility fallback.
    for (const host of ['work-dev-erpx.jesadakorn.com', 'work-dev-erpx.jesadakorn.com.', 'work-dev-erpx.jesadakorn.com:443', 'WORK-dev-erpx.jesadakorn.com', 'unknown-dev-erpx.jesadakorn.com']) {
      expect(await get(3104, host)).toEqual({ status: 404, body: 'Not Found\n' });
      const upgrade = await new Promise<string>((done, reject) => {
        const socket = connect(3104, '127.0.0.1'); let body = '';
        socket.on('connect', () => socket.write(`GET /_next/hmr HTTP/1.1\r\nHost: ${host}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n`));
        socket.on('data', chunk => body += chunk); socket.on('end', () => done(body)); socket.on('error', reject);
      });
      expect(upgrade).toContain('HTTP/1.1 404 Not Found');
    }
    expect(JSON.parse(await readFile(gateway.leasePath, 'utf8')).apps).toEqual([]);
    expect(appDefinition('apps').port).toBe(3216);
    expect(() => appDefinition('work')).toThrow('UNKNOWN_APP:work');
    expect(await get(3104,new URL(appDefinition('apps').origin).host)).toEqual({status:200,body:'apps'});
    const lease=JSON.parse(await readFile(gateway.leasePath,'utf8'));expect(lease.apps[0].id).toBe('apps');expect(lease.apps[0].identity.command).toContain(root+'/apps/launcher ');
  }finally{await gateway?.close();await rm(root,{recursive:true,force:true});}
},15_000);

it('retires Console HTTP and upgrades before app startup and sends health only to Account',async()=>{
 for(const port of [3104,3293])await free(port);
 const root=await realpath(await mkdtemp(join(tmpdir(),'erpx-retired-console-')));
 let gateway:Awaited<ReturnType<typeof startWorkspaceGateway>>|undefined;
 try{
  await mkdir(join(root,'node_modules/next/dist/bin'),{recursive:true});await mkdir(join(root,'apps/account'),{recursive:true});
  await writeFile(join(root,'package.json'),JSON.stringify({name:'erpx'}));await writeFile(join(root,'node_modules/next/package.json'),JSON.stringify({name:'next',type:'commonjs'}));
  await writeFile(join(root,'node_modules/next/dist/bin/next'),`const{createServer}=require('node:http'),{appendFileSync}=require('node:fs');if(process.env.ERPX_APP_ID!=='account')process.exit(2);createServer((req,res)=>{appendFileSync('account-requests.log',req.method+' '+req.url+'\\n');res.setHeader('X-ERPX-App','account');res.end('account-health');}).listen(Number(process.env.ERPX_APP_PORT),'127.0.0.1');`);
  gateway=await startWorkspaceGateway({root,node:process.execPath,port:3104,preview:false,fallback:null,appPorts:new Map([['account',3293]]),
   environment:{PATH:process.env.PATH,NODE_ENV:'development',ERPX_ENVIRONMENT:'local',ERPX_PRODUCT_ENVIRONMENT:'development',ERPX_PUBLIC_ORIGIN:'https://console-dev-erpx.jesadakorn.com',ERPX_PRODUCT_ROUTING:'enabled',ERPX_PRODUCT_SSO:'enabled',ERPX_CONSOLE_RETIRED:'enabled'},
   settings:()=>({version:1,activeApps:appIds,maxApps:4,idleMinutes:10,bundlers:{},defaultBundler:'webpack'})});
  for(const host of ['console-dev-erpx.jesadakorn.com','127.0.0.1:3104','localhost:3104','[::1]:3104'])for(const method of ['GET','HEAD','POST','PUT','PATCH','DELETE','OPTIONS']){
   const result=await new Promise<{status:number;body:string;location:unknown;cookie:unknown}>((done,reject)=>{
    const req=request({host:'127.0.0.1',port:3104,path:'/api/old-command?token=must-not-replay',method,headers:{Host:host},agent:false},res=>{
     let body='';res.on('data',chunk=>body+=chunk);res.on('end',()=>done({status:res.statusCode!,body,location:res.headers.location,cookie:res.headers['set-cookie']}));
    });req.on('error',reject);req.end(method==='POST'?'private-command-body':undefined);
   });
   expect(result.status).toBe(404);expect(result.location).toBeUndefined();expect(result.cookie).toBeUndefined();expect(result.body).not.toContain('must-not-replay');expect(result.body).not.toContain('private-command-body');expect(result.body).toBe(method==='HEAD'?'':'Not Found\n');
  }
  for(const host of ['console-dev-erpx.jesadakorn.com','127.0.0.1:3104','localhost:3104','[::1]:3104'])for(const path of ['/_next/hmr','/api/health','/api/ready']){
  const upgrade=await new Promise<string>((done,reject)=>{const socket=connect(3104,'127.0.0.1');let text='';socket.on('connect',()=>socket.write(`GET ${path} HTTP/1.1\r\nHost: ${host}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n`));socket.on('data',chunk=>text+=chunk);socket.on('end',()=>done(text));socket.on('error',reject);});
  expect(upgrade).toContain('HTTP/1.1 404 Not Found');}
  await expect(readFile(join(root,'account-requests.log'))).rejects.toMatchObject({code:'ENOENT'});
  for(const host of ['console-dev-erpx.jesadakorn.com','127.0.0.1:3104','localhost:3104','[::1]:3104'])expect(await get(3104,host,'/api/health')).toEqual({status:200,body:'account-health'});
  const reads=(await readFile(join(root,'account-requests.log'),'utf8')).trim().split('\n');expect(reads.length).toBeGreaterThanOrEqual(2);expect(new Set(reads)).toEqual(new Set(['GET /api/health']));
  const leases=JSON.parse(await readFile(gateway.leasePath,'utf8'));expect(leases.apps.map((app:{id:string})=>app.id)).toEqual(['account']);
 }finally{await gateway?.close();await rm(root,{recursive:true,force:true});}
},20_000);

it('cleans an owned cold startup during shutdown without waiting for its readiness deadline or replaying the request',async()=>{
 for(const port of [3104,3294])await free(port);
 const root=await realpath(await mkdtemp(join(tmpdir(),'erpx-stop-startup-')));
 let gateway:Awaited<ReturnType<typeof startWorkspaceGateway>>|undefined;
 try{
  await mkdir(join(root,'node_modules/next/dist/bin'),{recursive:true});await mkdir(join(root,'apps/account'),{recursive:true});
  await writeFile(join(root,'package.json'),JSON.stringify({name:'erpx'}));await writeFile(join(root,'node_modules/next/package.json'),JSON.stringify({name:'next',type:'commonjs'}));
  await writeFile(join(root,'node_modules/next/dist/bin/next'),`require('node:http').createServer((req,res)=>{res.statusCode=503;res.end('not-ready');}).listen(Number(process.env.ERPX_APP_PORT),'127.0.0.1');`);
  gateway=await startWorkspaceGateway({root,node:process.execPath,port:3104,preview:false,fallback:null,appPorts:new Map([['account',3294]]),environment:{PATH:process.env.PATH,NODE_ENV:'development'},settings:()=>({version:1,activeApps:['account'],maxApps:1,idleMinutes:10,bundlers:{},defaultBundler:'webpack'})});
  const response=get(3104,new URL(appDefinition('account').origin).host),deadline=Date.now()+3000;
  while(true){try{if(JSON.parse(await readFile(gateway.leasePath,'utf8')).apps.length)break;}catch{}if(Date.now()>deadline)throw Error('OWNED_STARTUP_NOT_REACHED');await pause(20);}
  const started=performance.now();await gateway.close();expect(performance.now()-started).toBeLessThan(3000);expect((await response).status).toBe(503);
  await free(3294);expect(JSON.parse(await readFile(gateway.leasePath,'utf8')).apps).toEqual([]);
 }finally{await gateway?.close();await rm(root,{recursive:true,force:true});}
},10_000);

it('deduplicates startup, refuses capacity without interrupting streams, and drains owned apps before closing', async () => {
  for (const port of [3104, 3290, 3291]) await free(port);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-supervisor-')));
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  let foreign: ReturnType<typeof createServer> | undefined;
  const streams: { req: ClientRequest; res: IncomingMessage }[] = [];
  try {
    await mkdir(join(root, 'node_modules/next/dist/bin'), { recursive: true });
    await mkdir(join(root, 'apps/account'), { recursive: true }); await mkdir(join(root, 'apps/learn'), { recursive: true });
    await writeFile(join(root, 'package.json'), '{"name":"erpx","private":true}');
    await writeFile(join(root, 'node_modules/next/package.json'), '{"name":"next","type":"commonjs"}');
    // This process fixture speaks HTTP and owns no database or business service.
    await writeFile(join(root, 'node_modules/next/dist/bin/next'), `const{createServer}=require('node:http'),{appendFileSync,existsSync,readFileSync}=require('node:fs');
if(process.env.ERPX_PROCESS_ROLE!=='app')process.exit(2);const id=process.env.ERPX_APP_ID,port=Number(process.argv[process.argv.indexOf('--port')+1]);if(process.env.ERPX_APP_PORT!==String(port))process.exit(3);const previous=existsSync('starts.log')?readFileSync('starts.log','utf8'):'';appendFileSync('starts.log',id+'\\n');if(!previous.split('\\n').includes(id))setTimeout(()=>process.exit(1),id==='account'?80:800);let held,readyObserved=false;
const server=createServer((req,res)=>{res.setHeader('X-ERPX-App',id);if(req.url==='/cancelled-upgrade')appendFileSync('cancelled-upgrade.log','forwarded');if(req.url==='/api/health'){res.write('probing');res.once('finish',()=>readyObserved=true);setTimeout(()=>res.end(id),40);return;}if(req.url==='/stream'){held=res;res.writeHead(200,{'Content-Type':'text/event-stream'});res.write('data: held\\n\\n');return;}if(req.url==='/release'){held?.end('data: done\\n\\n');held=undefined;}res.end(readyObserved?id:'health response was cancelled');});
server.on('upgrade',(req,socket,head)=>{if(req.url==='/cancelled-upgrade')appendFileSync('cancelled-upgrade.log','forwarded');socket.on('error',()=>socket.destroy());socket.on('end',()=>socket.end());const accept=require('node:crypto').createHash('sha1').update(String(req.headers['sec-websocket-key'])+'258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');socket.write('HTTP/1.1 101 Switching Protocols\\r\\nConnection: Upgrade\\r\\nUpgrade: websocket\\r\\nSec-WebSocket-Accept: '+accept+'\\r\\nX-Source-Host: '+req.headers.host+'\\r\\nX-Source-Origin: '+req.headers.origin+'\\r\\n\\r\\n');if(head.length)socket.write(head);socket.on('data',chunk=>socket.write(chunk));});server.listen(port,'127.0.0.1');`);
    let budget=1;
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3290], ['learn', 3291]]), environment: { NODE_ENV: "development", PATH: process.env.PATH, ERPX_PROCESS_ROLE: "jobs", ERPX_DEV_MAX_APPS:"12" },
      settings: () => ({ version: 1, activeApps: ['account', 'learn'], maxApps: budget, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const account = new URL(appDefinition('account').origin).host, learn = new URL(appDefinition('learn').origin).host;
    foreign = createServer();
    await new Promise<void>((done,reject)=>{foreign!.once('error',reject);foreign!.listen({port:3290,host:'::1',ipv6Only:true},()=>done());});
    expect((await get(3104,account)).status).toBe(503);
    expect(foreign.listening).toBe(true);
    await new Promise<void>(done=>foreign!.close(()=>done()));foreign=undefined;
    const first = await Promise.all([get(3104, account), get(3104, account), get(3104, account)]);
    expect(first.map(result => result.body)).toEqual(['account', 'account', 'account']);
    expect((await readFile(join(root, 'starts.log'), 'utf8')).trim().split('\n')).toEqual(['account', 'account']);
    const warmed=await prewarmHost(account,'account');expect(warmed.code,warmed.stderr).toBe(0);expect(JSON.parse(warmed.stdout).prewarmed).toEqual(['account']);
    const mismatched=await prewarmHost(account,'learn');expect(mismatched.code).toBe(1);expect(mismatched.stderr).toContain('APP_PREWARM_FAILED:learn');
    expect((await readFile(join(root,'starts.log'),'utf8')).trim().split('\n')).toEqual(['account','account']);
    streams.push(await stream(account));
    expect((await get(3104, learn)).status).toBe(503);
    expect(JSON.parse(await readFile(gateway.leasePath, 'utf8')).apps.map((app: { id: string }) => app.id)).toEqual(['account']);
    streams[0].req.destroy(); streams[0].res.destroy(); await pause(50);
    await gateway.prewarm('learn');
    expect(await get(3104, learn)).toEqual({ status: 200, body: 'learn' });
    budget=2;
    const cold=gateway.prewarm('account'),startedDeadline=Date.now()+10_000;
    while((await readFile(join(root,'starts.log'),'utf8')).trim().split('\n').filter(id=>id==='account').length<3){if(Date.now()>startedDeadline)throw Error('EXPECTED_COLD_ACCOUNT_START');await pause(10);}
    const cancelled=connect(3104,'127.0.0.1');
    await new Promise<void>((done,reject)=>{cancelled.once('connect',done);cancelled.once('error',reject);});
    cancelled.write(`GET /cancelled-upgrade HTTP/1.1\r\nHost: ${account}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n`);
    await pause(20);cancelled.destroy();
    const hot=get(3104,learn);
    expect(await Promise.race([hot.then(()=> 'hot'),cold.then(()=> 'cold')])).toBe('hot');
    expect(await hot).toEqual({status:200,body:'learn'});await cold;
    await expect(readFile(join(root,'cancelled-upgrade.log'))).rejects.toMatchObject({code:'ENOENT'});
    const echoed=await upgradeEcho(account);
    expect(echoed.headers).toContain('HTTP/1.1 101');expect(echoed.headers).toContain(`X-Source-Host: ${account}`);expect(echoed.headers).toContain(`X-Source-Origin: https://${account}`);
    expect(echoed.body).toEqual(Buffer.from([0,255,1,2,3,128,5]));
    expect((await get(3104, new URL(appDefinition('finance').origin).host)).status).toBe(503);
    streams.push(await stream(learn));
    const pid = JSON.parse(await readFile(gateway.leasePath, 'utf8')).apps[0].pid as number;
    let closed = false; const closing = gateway.close().then(() => { closed = true; }); await pause(100);
    expect(closed).toBe(false); expect(() => process.kill(pid, 0)).not.toThrow();
    await get(3291, learn, '/release'); await closing;
    expect(closed).toBe(true); expect(JSON.parse(await readFile(gateway.leasePath, 'utf8')).apps).toEqual([]);
    expect(() => process.kill(pid, 0)).toThrow();
    expect((await readFile(join(root, 'starts.log'), 'utf8')).trim().split('\n')).toEqual(['account', 'account', 'learn', 'learn', 'account']);
  } finally {
    for (const item of streams) { item.req.destroy(); item.res.destroy(); }
    if(foreign)await new Promise<void>(done=>foreign!.close(()=>done()));
    await gateway?.close(); await rm(root, { recursive: true, force: true });
  }
}, 30_000);

function compiledRouting(){
 return{schema:'erpx-compiled-routing/v1' as const,hosts:Object.fromEntries(appIds.map(id=>[`${id}.fixture.invalid`,id])),ports:Object.fromEntries(appIds.map((id,index)=>[id,id==='finance'?3298:3200+index]))};
}

it('routes operator readiness through the Rust loopback authority in both gateways', async () => {
  const { startCompiledWorkspaceGateway } = await import('../../../scripts/local/compiled-workspace-gateway');
  for (const port of [3104, 3299]) await free(port);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-operator-readiness-')));
  const seen: Array<Pick<IncomingMessage, 'url' | 'method' | 'headers'>> = [];
  const native = createServer((req, res) => {
    seen.push({ url: req.url, method: req.method, headers: req.headers });
    const status = seen.length === 1 ? 200 : 503;
    res.writeHead(status, { 'Cache-Control': 'private, no-store' });
    res.end(JSON.stringify({ status: status === 200 ? 'ready' : 'unavailable' }));
  });
  let gateway: { close(): Promise<void> } | undefined;
  const check = (host: string, method: string) => new Promise<{ status: number; body: string; cache?: string; allow?: string }>((resolve, reject) => {
    const req = request({
      host: '127.0.0.1', port: 3104, path: '/api/ready?arbitrary=1', method,
      headers: { Host: host, Cookie: 'private=1', 'X-Forwarded-Host': 'foreign.invalid' },
      agent: false,
    }, res => {
      let body = '';
      res.on('data', chunk => body += chunk);
      res.on('end', () => resolve({ status: res.statusCode!, body, cache: res.headers['cache-control'], allow: res.headers.allow }));
    });
    req.on('error', reject);
    req.end();
  });
  await new Promise<void>((resolve, reject) => {
    native.once('error', reject);
    native.listen(3299, '127.0.0.1', resolve);
  });
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({
      root, node: process.execPath, port: 3104, preview: false, fallback: null,
      environment: {
        NODE_ENV: 'development', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development',
        ERPX_PUBLIC_ORIGIN: 'https://console-dev-erpx.jesadakorn.com', ERPX_PRODUCT_ROUTING: 'enabled',
        ERPX_PRODUCT_SSO: 'enabled', ERPX_CONSOLE_RETIRED: 'enabled',
        ERPX_DEV_NATIVE_API: 'http://localhost:3299', ERPX_DEV_NATIVE_PATHS: '/api/ready',
      },
      settings: () => ({ version: 1, activeApps: appIds, maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }),
    });
    expect(await check('console-dev-erpx.jesadakorn.com', 'GET')).toMatchObject({
      status: 200, body: '{"status":"ready"}', cache: 'no-store',
    });
    expect(await check('127.0.0.1:3104', 'HEAD')).toMatchObject({ status: 503, body: '', cache: 'no-store' });
    expect((await check('console-dev-erpx.jesadakorn.com', 'OPTIONS')).status).toBe(404);
    await gateway.close();
    gateway = undefined;

    gateway = await startCompiledWorkspaceGateway({ ...compiledRouting(), api: 3299 }, 3104);
    expect(await check('finance.fixture.invalid', 'GET')).toMatchObject({
      status: 503, body: '{"status":"unavailable"}', cache: 'no-store',
    });
    expect(await check('finance.fixture.invalid', 'OPTIONS')).toMatchObject({ status: 204, allow: 'GET, HEAD, OPTIONS' });
    expect(await check('finance.fixture.invalid', 'POST')).toMatchObject({ status: 405 });
    expect(await check('unknown.fixture.invalid', 'GET')).toMatchObject({ status: 421 });
    expect(seen.map(entry => [entry.method, entry.url, entry.headers.host])).toEqual([
      ['GET', '/internal/operator-readiness', '127.0.0.1:3299'],
      ['HEAD', '/internal/operator-readiness', '127.0.0.1:3299'],
      ['GET', '/internal/operator-readiness', '127.0.0.1:3299'],
    ]);
    for (const entry of seen) {
      expect(entry.headers.cookie).toBeUndefined();
      expect(entry.headers['x-forwarded-host']).toBeUndefined();
    }
  } finally {
    await gateway?.close();
    await new Promise<void>(resolve => native.close(() => resolve()));
    await rm(root, { recursive: true, force: true });
  }
});

it('routes only the OASIS walkthrough APIs to Rust and rejects foreign hosts, tenants and methods', async () => {
  const {oasisDemoRouting, isOasisDemoRouting, selectOasisDemoTarget} = await import('../../../scripts/local/compiled-workspace-gateway');
  const holding = 'oasisdreamhouse-demo.jesadakorn.com', account = 'account-oasisdreamhouse-demo.jesadakorn.com';
  const base = '/api/v1/holdings/oasis-demo';
  const target = (path: string, method = 'GET', host = holding) => selectOasisDemoTarget(host, path, method);
  expect(isOasisDemoRouting({schema:oasisDemoRouting.schema})).toBe(true);
  expect(isOasisDemoRouting({schema:oasisDemoRouting.schema, api:3101})).toBe(false);
  expect(target('/')).toMatchObject({port:3289, native:false, path:'/'});
  expect(target('/applications')).toMatchObject({port:3289, native:false, path:'/applications'});
  expect(target('/sales/sales/documents/quote')).toMatchObject({port:3288, native:false});
  expect(target('/__erpx/sales/_next/static/chunks/app.js')).toMatchObject({port:3288, native:false});
  expect(target('/launch?app=sales')).toMatchObject({port:3288, native:false});
  expect(target('/apps/work/actions')).toMatchObject({port:3289, native:false});
  expect(target('/login', 'GET', account)).toMatchObject({port:3287, native:false});
  for (const [host, method, path] of [
    [account, 'POST', '/api/auth/sign-in/email'], [account, 'GET', '/sso/authorize'], [holding, 'GET', '/sso/start'],
    [account, 'GET', '/api/v1/account/time-preference'], [holding, 'GET', '/api/v1/account/time-preference'],
    [holding, 'PATCH', '/api/v1/account/time-preference'],
    [holding, 'GET', '/sso/callback'], [holding, 'POST', `${base}/assignments/active`], [holding, 'POST', `${base}/companies/active`],
    [holding, 'POST', `${base}/crm/activities`], [holding, 'POST', `${base}/crm/activities/activity-1/changes`],
    [holding, 'POST', `${base}/crm/leads/lead-1/changes`], [holding, 'POST', `${base}/crm/leads/lead-1/opportunity/changes`],
    [holding, 'POST', `${base}/commerce/orders`], [holding, 'POST', `${base}/commerce/orders/order-1`],
    [holding, 'GET', `${base}/commerce/pending-quotations`],
    [holding, 'GET', `${base}/commerce/orders/order-1`], [holding, 'POST', `${base}/commerce/orders/order-1/transition`],
    [holding, 'GET', `${base}/reports/sales-crm`],
    [holding, 'GET', `${base}/feed`], [holding, 'POST', `${base}/feed`],
    [holding, 'GET', `${base}/posts/post-1/comments`], [holding, 'POST', `${base}/posts/post-1/comments`],
  ]) expect(target(path!, method, host)).toMatchObject({port:3382, native:true, path});
  expect(target('/__erpx/apps/api/v1/workspace-preference', 'POST')).toMatchObject({
    port:3382, native:true, path:`${base}/workspace-preference`, workspacePreference:true,
  });
  expect(target('/api/v1/workspace-preference')).toEqual({status:405, allow:'POST'});
  expect(target('/api/v1/workspace-preference', 'POST', account)).toEqual({status:404});
  expect(target(`${base}/workspace-preference`, 'POST')).toEqual({status:404});
  expect(target(`/__erpx/sales${base}/branches/phuket/departments/sales/crm/activities?x=a%2Fb`, 'POST')).toEqual({
    port:3382, native:true, path:`${base}/crm/activities?x=a%2Fb`, workspace:{branch:'phuket', department:'sales'}, workContext:true,
  });
  expect(target(`/__erpx/apps${base}/branches/phuket/commerce/pending-quotations`)).toMatchObject({
    port:3382, native:true, path:`${base}/commerce/pending-quotations`, workspace:{branch:'phuket'}, workContext:true,
  });
  expect(target(`${base}/commerce/pending-quotations`, 'POST')).toEqual({status:405, allow:'GET, HEAD'});
  expect(target(`${base}/commerce/pending-quotations`, 'GET', account)).toEqual({status:404});
  expect(target(`${base}/commerce/orders/order-1`, 'PATCH')).toEqual({status:405, allow:'GET, HEAD, POST'});
  for (const suffix of ['', '/price-list-1', '/price-list-1/edit']) {
    expect(target(`/__erpx/sales${base}/commerce/pricing${suffix}`, 'POST')).toMatchObject({
      port:3382, native:true, path:`${base}/sales/pricing${suffix}`, workContext:true,
    });
  }
  expect(target(`${base}/commerce/pricing`)).toEqual({status:405, allow:'POST'});
  expect(target(`${base}/commerce/pricing/price-list-1/unexpected`, 'POST')).toEqual({status:404});
  expect(target(`${base}/sales/price-list-workspace`)).toEqual({status:404});
  expect(target(`${base}/people-payroll/leave-policy-history`)).toEqual({status:404});
  for (const path of ['/api/auth/sign-up/email', '/sso/authorize', '/api/v1/holdings/acme/crm/activities', `${base}/crm`,
    `${base}/reports/crm-marketing`, `${base}/commerce/orders/order-1/fulfill`, `${base}/crm/leads/%2F/changes`,
    '/internal/session-context', '/admin', '/__erpx/admin/_next/static/chunks/app.js', '/launch?app=admin']) expect(target(path)).toEqual({status:404});
  expect(target('/sso/start', 'GET', account)).toEqual({status:404});
  expect(target('/sales', 'GET', `${holding}.invalid`)).toEqual({status:421});
});
it('requires complete unique compiled app routing and rejects reserved ports before listening',async()=>{
 const {validateCompiledRouting,startCompiledWorkspaceGateway}=await import('../../../scripts/local/compiled-workspace-gateway');
 const routing=compiledRouting();expect(Object.keys(validateCompiledRouting(routing).ports)).toHaveLength(21);
 expect(()=>validateCompiledRouting({...routing,ports:{...routing.ports,finance:3000}})).toThrow('INVALID_COMPILED_APP_PORT');
 expect(()=>validateCompiledRouting({...routing,hosts:{...routing.hosts,'outside.invalid':'compat'}})).toThrow('INVALID_COMPILED_HOST');
 expect(()=>validateCompiledRouting({...routing,hosts:{}})).toThrow('EXACT_COMPILED_ROUTING_REQUIRED');
 for(const port of [3000,3001,8080,3298])await expect(startCompiledWorkspaceGateway(routing,port)).rejects.toThrow('EXPLICIT_GATEWAY_PORT_REQUIRED');
});
it('compiled gateway preserves streaming, cookies, mutation bytes and upgraded head/tail without request replay',async()=>{
 await free(3104);await free(3298);
 const {startCompiledWorkspaceGateway}=await import('../../../scripts/local/compiled-workspace-gateway');
 const observed:Array<{url:string;host:string;origin:string;body:Buffer}>=[];
 let mutations=0,releaseStream=()=>{};
 const streamGate=new Promise<void>(done=>{releaseStream=done;});
 const upstream=createServer(async(req,res)=>{
  const chunks:Buffer[]=[];for await(const chunk of req)chunks.push(Buffer.from(chunk));
  observed.push({url:req.url!,host:req.headers.host!,origin:req.headers.origin!,body:Buffer.concat(chunks)});
  if(req.url==='/fail'){mutations++;res.destroy();return;}
  res.setHeader('Set-Cookie',['__Host-one=1; Secure; Path=/','__Host-two=2; Secure; Path=/']);
  if(req.url==='/stream'){res.setHeader('Content-Type','text/event-stream');res.write('data: first\n\n');await streamGate;res.end('data: last\n\n');return;}
  res.setHeader('Content-Type','text/x-component');res.end(Buffer.concat(chunks));
 });
 upstream.on('upgrade',(req,socket,head)=>{
  observed.push({url:req.url!,host:req.headers.host!,origin:req.headers.origin!,body:head});
  socket.write('HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSet-Cookie: first=1\r\nSet-Cookie: second=2\r\n\r\n');
  if(head.length)socket.write(head);socket.on('data',chunk=>socket.write(chunk));socket.once('end',()=>socket.destroy());socket.once('error',()=>socket.destroy());
 });
 await new Promise<void>((done,reject)=>{upstream.once('error',reject);upstream.listen(3298,'127.0.0.1',()=>done());});
 const gateway=await startCompiledWorkspaceGateway(compiledRouting(),3104);
 try{
  const body=Buffer.from([0,255,1,13,10,128]);
  const result=await new Promise<{body:Buffer;cookies:string[]|undefined;type:string|undefined}>((done,reject)=>{
   const req=request({host:'127.0.0.1',port:3104,path:'/api/write?value=a%2Fb&value=c',method:'POST',headers:{Host:'finance.fixture.invalid',Origin:'https://finance.fixture.invalid','Content-Type':'multipart/form-data; boundary=fixture','Content-Length':body.length},agent:false},res=>{
    const chunks:Buffer[]=[];res.on('data',chunk=>chunks.push(Buffer.from(chunk)));res.once('end',()=>done({body:Buffer.concat(chunks),cookies:res.headers['set-cookie'],type:res.headers['content-type']}));
   });req.once('error',reject);req.end(body);
  });
  expect(result.body).toEqual(body);expect(result.cookies).toHaveLength(2);expect(result.type).toBe('text/x-component');
  expect(observed[0]).toEqual({url:'/api/write?value=a%2Fb&value=c',host:'finance.fixture.invalid',origin:'https://finance.fixture.invalid',body});
  const streamed=await new Promise<{first:string;end:Promise<string>}>((done,reject)=>{
   const req=request({host:'127.0.0.1',port:3104,path:'/stream',headers:{Host:'finance.fixture.invalid'},agent:false},res=>{
    let all='';const end=new Promise<string>((finish,fail)=>{res.on('data',chunk=>all+=chunk);res.once('end',()=>finish(all));res.once('error',fail);});
    res.once('data',chunk=>done({first:chunk.toString(),end}));
   });req.once('error',reject);req.end();
  });expect(streamed.first).toBe('data: first\n\n');releaseStream();expect(await streamed.end).toBe('data: first\n\ndata: last\n\n');
  expect((await get(3104,'outside.fixture.invalid')).status).toBe(421);
  expect((await get(3104,'finance.fixture.invalid','/fail')).status).toBe(503);expect(mutations).toBe(1);
  const echoed=await new Promise<Buffer>((done,reject)=>{
   const socket=connect(3104,'127.0.0.1');let bytes=Buffer.alloc(0),tailSent=false;
   const timeout=setTimeout(()=>{socket.destroy();reject(new Error('COMPILED_UPGRADE_TIMEOUT'));},5000);
   socket.once('error',reject);socket.once('connect',()=>socket.write(Buffer.concat([Buffer.from('GET /hmr?key=a%2Fb HTTP/1.1\r\nHost: finance.fixture.invalid\r\nOrigin: https://finance.fixture.invalid\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n'),body])));
   socket.on('data',chunk=>{
    bytes=Buffer.concat([bytes,Buffer.from(chunk)]);const index=bytes.indexOf('\r\n\r\n');
    if(index<0)return;
    if(!tailSent){tailSent=true;socket.write(body);}
    if(bytes.length-index-4===body.length*2){clearTimeout(timeout);socket.destroy();done(bytes);}
   });
  });
  const boundary=echoed.indexOf('\r\n\r\n');expect(echoed.subarray(boundary+4)).toEqual(Buffer.concat([body,body]));
  expect(echoed.subarray(0,boundary).toString()).toContain('Set-Cookie: first=1\r\nSet-Cookie: second=2');
  expect(observed.at(-1)?.url).toBe('/hmr?key=a%2Fb');expect(observed.at(-1)?.origin).toBe('https://finance.fixture.invalid');
 }finally{releaseStream();await gateway.close();await new Promise<void>(done=>upstream.close(()=>done()));}
},20000);


it('expands checked-in native cutover paths for dev holding hosts',async()=>{
 const {expandNativeApiPaths}=await import('../../../scripts/local/native-api-paths');
 const expanded=expandNativeApiPaths({holdingPrefixes:['field-service','pms/reports'],holdingPaths:[{method:'GET',path:'customers'}],platform:[{host:'admin.example.test',method:'GET',path:'/api/v1/platform/operations'}],platformPrefixes:[{host:'admin.example.test',path:'/api/v1/platform/billing/ai-gateway'}],rewrites:['/records/search=/records/native-search']},[{hostname:'acme.example.test',holdingSlug:'acme'}]);
 expect(expanded.paths).toBe('acme.example.test|/api/v1/holdings/acme/field-service,acme.example.test|/api/v1/holdings/acme/pms/reports,acme.example.test|GET|/api/v1/holdings/acme/customers,admin.example.test|GET|/api/v1/platform/operations,admin.example.test|/api/v1/platform/billing/ai-gateway');
 expect(expanded.rewrites).toBe('/records/search=/records/native-search');
});

it('routes /api to the native service, strips browser context and resolves session context',async()=>{
 await free(3104);await free(3298);await free(3299);
 const {startCompiledWorkspaceGateway}=await import('../../../scripts/local/compiled-workspace-gateway');
 const {stripInternalHeaders,nativeApiPath}=await import('../../../scripts/local/native-api-proxy');
 expect(stripInternalHeaders({host:'finance.fixture.invalid',cookie:'a=1','x-erpx-context-company':'evil','x-forwarded-for':'1.2.3.4','x-keep':'ok'})).toEqual({host:'finance.fixture.invalid',cookie:'a=1','x-keep':'ok'});
 expect(nativeApiPath({NODE_ENV:'test',ERPX_DEV_NATIVE_PATHS:'finance.fixture.invalid|/api/a,/api/b'},'/api/a/x','finance.fixture.invalid')).toBe(true);
 expect(nativeApiPath({NODE_ENV:'test',ERPX_DEV_NATIVE_PATHS:'finance.fixture.invalid|/api/a,/api/b'},'/api/a/x','other.fixture.invalid')).toBe(false);
 expect(nativeApiPath({NODE_ENV:'test',ERPX_DEV_NATIVE_PATHS:'finance.fixture.invalid|/api/a,/api/b'},'/api/b','other.fixture.invalid')).toBe(true);
 const routeEnv = {NODE_ENV:'test' as const, ERPX_DEV_NATIVE_PATHS:'finance.fixture.invalid|GET|/api/v1/holdings/{holding}/records/{module}'};
 const nativePath = '/api/v1/holdings/acme/records/case';
 expect(nativeApiPath(routeEnv, `${nativePath}?q=a%2Fb`, 'finance.fixture.invalid', 'GET')).toBe(true);
 expect(nativeApiPath(routeEnv, nativePath, 'finance.fixture.invalid', 'POST')).toBe(false);
 expect(nativeApiPath(routeEnv, nativePath, 'other.fixture.invalid', 'GET')).toBe(false);
 expect(nativeApiPath(routeEnv, `${nativePath}/suggestions`, 'finance.fixture.invalid', 'GET')).toBe(false);
 expect(nativeApiPath(routeEnv, `${nativePath}%2Fsuggestions`, 'finance.fixture.invalid', 'GET')).toBe(false);
 const seen:Array<{path:string;company:string|undefined;user:string|undefined;modules:string|undefined;requested:string|undefined;transport:string|undefined}>=[];
 const api=createServer((req,res)=>{
  if((req.url??'').startsWith('/internal/session-context')){
   if(req.headers.origin!=='http://127.0.0.1:3299'){res.statusCode=403;res.end('non-loopback');return;}
   res.setHeader('Content-Type','application/json');res.end(JSON.stringify({data:{companyId:'native-company',userId:'native-user',modules:['finance.read','work.read']}}));return;
  }
  seen.push({path:req.url!,company:req.headers['x-erpx-context-company'] as string|undefined,user:req.headers['x-erpx-context-user'] as string|undefined,modules:req.headers['x-erpx-context-modules'] as string|undefined,requested:req.headers['x-erpx-requested-company'] as string|undefined,transport:req.headers['x-erpx-api-transport'] as string|undefined});
  res.setHeader('Content-Type','application/json');res.end(JSON.stringify({native:true}));
 });
 const app=createServer((_,res)=>{res.setHeader('Content-Type','application/json');res.end(JSON.stringify({app:true}));});
 await new Promise<void>((done,reject)=>{api.once('error',reject);api.listen(3299,'127.0.0.1',()=>done());});
 await new Promise<void>((done,reject)=>{app.once('error',reject);app.listen(3298,'127.0.0.1',()=>done());});
 const gateway=await startCompiledWorkspaceGateway({...compiledRouting(),api:3299},3104);
 try{
  const response=await new Promise<{status:number;body:string}>((done,reject)=>{
   const req=request({host:'127.0.0.1',port:3104,path:'/api/v1/holdings/acme/finance/journals',headers:{Host:'finance.fixture.invalid',Cookie:'erpx_session=1','x-erpx-context-company':'spoofed','x-erpx-requested-company':'selected','x-erpx-api-transport':'spoofed'},agent:false},res=>{
    const chunks:Buffer[]=[];res.on('data',chunk=>chunks.push(Buffer.from(chunk)));res.once('end',()=>done({status:res.statusCode??0,body:Buffer.concat(chunks).toString()}));
   });req.once('error',reject);req.end();
  });
  expect(response).toEqual({status:200,body:'{"native":true}'});
  expect(seen).toEqual([{path:'/api/v1/holdings/acme/finance/journals',company:'native-company',user:'native-user',modules:'finance.read,work.read',requested:undefined,transport:'public'}]);
  const quality = '/api/v1/holdings/acme/quality';
  expect((await get(3104, 'finance.fixture.invalid', quality)).status).toBe(401);
  expect(await get(3104, 'finance.fixture.invalid', quality, {Cookie: 'erpx_session=fixture'}))
    .toEqual({status:200, body:'{"native":true}'});
  expect(seen.at(-1)).toMatchObject({path: quality, company: 'native-company', transport: 'public'});
  expect(await get(3104, 'finance.fixture.invalid', '/__erpx/finance/api/v1/account/time-preference', {
    Cookie:'erpx_session=fixture', 'x-erpx-context-user':'forged',
  })).toEqual({status:200, body:'{"native":true}'});
  expect(seen.at(-1)).toMatchObject({path:'/api/v1/account/time-preference',user:undefined,transport:'public'});
  expect((await get(3104, 'finance.fixture.invalid', '/__erpx/sales/api/v1/account/time-preference')).status).toBe(404);
  const page=await new Promise<{status:number;body:string}>((done,reject)=>{
   const req=request({host:'127.0.0.1',port:3104,path:'/page',headers:{Host:'finance.fixture.invalid'},agent:false},res=>{
    const chunks:Buffer[]=[];res.on('data',chunk=>chunks.push(Buffer.from(chunk)));res.once('end',()=>done({status:res.statusCode??0,body:Buffer.concat(chunks).toString()}));
   });req.once('error',reject);req.end();
  });
  expect(page).toEqual({status:200,body:'{"app":true}'});
 }finally{await gateway.close();await new Promise<void>(done=>api.close(()=>done()));await new Promise<void>(done=>app.close(()=>done()));}
},20000);

it('proxies Handover, Social, supplier bill policy, Guided Intake and Portal with their native authority', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-native-handover-')));
  const host = 'acme.jesadakorn.com';
  const path = '/api/v1/holdings/acme/handover/post-1/acknowledgement';
  const origin = `https://${host}`;
  const cookie = 'erpx_session=fixture';
  const seen: Array<{ method?: string; url?: string; headers: import('node:http').IncomingHttpHeaders }> = [];
  const socialBodies: string[] = [];
  const socialRoutes = ['follow', 'reaction'].map(action => `/api/v1/holdings/acme/posts/post-1/${action}`);
  const socialResponse = '{"data":{"active":true}}';
  const policyPath = '/api/v1/holdings/acme/supplier-bills/policy';
  const policyBodies: string[] = [];
  const policyResponse = '{"data":{"id":"company","version":2,"matchingMode":"required"}}';
  const calendarPath = '/api/v1/holdings/acme/leave/calendar';
  const directoryPath = '/api/v1/holdings/acme/people-public-directory';
  const salesReviewsPath = '/api/v1/holdings/acme/customer-reviews/counts';
  const withdrawalPath = '/api/v1/holdings/acme/attachment-links/evidence%201/withdraw';
  const withdrawalBody = '{"reason":"Duplicate evidence"}';
  const withdrawalReply = '{"data":{"id":"evidence 1","status":"withdrawn"}}';
  const agentPath = '/api/v1/holdings/acme/agents';
  const staffPath = '/api/v1/holdings/acme/staff-tasks';
  const staffCommand = '{"action":"start","expectedVersion":3}';
  const staffResponse = '{"data":{"id":"task 1"}}';
  const staffBodies: string[] = [];
  const agentCommand = '{"entity":"agent","action":"retire","id":"agent-1"}';
  const agentBodies: string[] = [];
  const agentEvidence = '{"data":{"now":1764648000000,"invocations":[],"sessions":[]}}';
  const financeRootPath = '/api/v1/holdings/acme/finance';
  const financeCostSourcesPath = financeRootPath + '/project-cost-sources';
  const financeCostSourcesAlias = financeCostSourcesPath + '/browser-ingress';
  const financeCostSourcesResponse = '{"data":[{"id":"journal-line-1"}]}';
  const financeRootResponse = '{"data":{"charts":[],"journals":[],"invoices":[],"payments":[],"report":{}}}';
  const assetsPath = '/api/v1/holdings/acme/assets';
  const customerAccessPath = '/api/v1/holdings/acme/customer-access';
  const customerBrowserPath = customerAccessPath + '/browser-ingress/root';
  const customerAccessSources = '{"data":{"sources":[{"id":"order-1","number":"SO-1","name":"Customer","version":1}]}}';
  const customerAccessReply = '{"data":{"id":"binding-1","status":"pending","version":1}}';
  const customerAccessCommand = '{"orderId":"order-1","sourceVersion":1}';
  const customerAccessBodies: string[] = [];
  const assetCommand = '{"id":"asset-1","action":"place","expectedVersion":1}';
  const assetResponse = '{"data":{"id":"asset-1","version":2,"status":"placed"}}';
  const assetBodies: string[] = [];
  const maintenancePath = '/api/v1/holdings/acme/maintenance';
  const plansPath = maintenancePath + '/plans';
  const workCommand = '{"id":"work-1","action":"start","expectedVersion":1}';
  const workResponse = '{"data":{"id":"work-1","version":2,"status":"in_progress"}}';
  const planCommand = '{"id":"plan-1","action":"approve","expectedVersion":1}';
  const planResponse = '{"data":{"id":"plan-1","version":2,"status":"active"}}';
  const maintenanceBodies: string[] = [];
  const salesReviewsResponse = '{"data":{"reviews":[{"kind":"identity","count":0},{"kind":"duplicates","count":3},{"kind":"access","count":2}]}}';
  let calendarContextRequests = 0;
  const portalPath = '/api/customer-portal/acme/tickets/ticket-123/acknowledgements';
  const portalBody = '{"responseId":"response-123","expectedBindingVersion":2,"responseVersion":1}';
  const portalResponse = '{"data":{"status":"acknowledged"}}';
  let portalContextRequests = 0;
  const profilePath = '/api/v1/holdings/acme/profiles/me';
  const profileBody = '{"bio":"Fixture","links":[],"version":0}';
  const intakePath = '/api/v1/holdings/acme/assistant/intake';
  const intakeBody = '{"message":"Prepare a guided request"}';
  const intakeResponse = '{"data":{"enabled":true}}';
  const intakeBodies: string[] = [];
  const upstream = createServer((req, res) => {
    res.setHeader('Content-Type', 'application/json');
    if (req.url === '/internal/session-context?holding=acme') {
      if (req.headers.cookie === 'erpx_session=portal-fixture') portalContextRequests++;
      if (req.headers.cookie === 'erpx_session=leave-fixture') calendarContextRequests++;
      if (req.headers.host !== host || req.headers.cookie !== cookie) {
        res.writeHead(401);
        res.end('{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}');
        return;
      }
      const companyId = req.headers['x-erpx-requested-company'] === 'alternate-company'
        ? 'alternate-company' : 'company';
      res.end(JSON.stringify({data: {companyId, userId:'reader', assignmentId:'assignment',
        revision:3, assignmentVersion:2, modules:['operations','procurement']}}));
      return;
    }
    seen.push({method: req.method, url: req.url, headers: req.headers});
    if (req.method === 'PUT' && socialRoutes.includes(req.url ?? '')) {
      let body = '';
      req.setEncoding('utf8');
      req.on('data', chunk => body += chunk);
      req.on('end', () => {
        socialBodies.push(body);
        res.end(socialResponse);
      });
      return;
    }
    if (req.method === 'POST' && req.url === policyPath) {
      let body = '';
      req.setEncoding('utf8');
      req.on('data', chunk => body += chunk);
      req.on('end', () => {
        policyBodies.push(body);
        res.end(policyResponse);
      });
      return;
    }
    if (req.url === withdrawalPath && req.method === 'POST') {
      let body = '';
      req.setEncoding('utf8');
      req.on('data', chunk => body += chunk);
      req.on('end', () => res.end(body === withdrawalBody ? withdrawalReply : '{}'));
      return;
    }
    if (req.url?.split('?', 1)[0] === staffPath || req.url === staffPath + '/task%201/transition') {
      if (req.method === 'POST') {
        let body = '';
        req.setEncoding('utf8');
        req.on('data', chunk => body += chunk);
        req.on('end', () => {
          staffBodies.push(body);
          res.end(staffResponse);
        });
        return;
      }
      res.end(staffResponse);
      return;
    }
    if (req.url?.split('?', 1)[0] === agentPath) {
      if (req.method === 'POST') {
        let body = '';
        req.setEncoding('utf8');
        req.on('data', chunk => body += chunk);
        req.on('end', () => {
          agentBodies.push(body);
          res.end('{"data":{"id":"agent-1","state":"retired"}}');
        });
      } else res.end(agentEvidence);
      return;
    }
    if (req.method === 'POST' && req.url?.split('?', 1)[0] === financeCostSourcesPath) {
      res.statusCode = 404;
      res.end('{"error":{"code":"NOT_FOUND","message":"Finance resource not found."}}');
      return;
    }
    if (req.url?.split('?', 1)[0] === financeCostSourcesAlias) {
      res.end(financeCostSourcesResponse);
      return;
    }
    if (req.url?.split('?', 1)[0] === financeRootPath) {
      res.end(financeRootResponse);
      return;
    }
    if (req.url?.split('?', 1)[0] === customerBrowserPath) {
      if (req.method === 'POST') {
        let body = '';
        req.setEncoding('utf8');
        req.on('data', chunk => body += chunk);
        req.on('end', () => {
          customerAccessBodies.push(body);
          res.end(customerAccessReply);
        });
      } else if (new URL(req.url!, origin).searchParams.size !== 0) {
        res.writeHead(422);
        res.end('{"error":{"code":"CUSTOMER_ACCESS_SOURCES_REQUEST_INVALID"}}');
      } else {
        res.end(customerAccessSources);
      }
      return;
    }
    if (req.url === assetsPath && req.method === 'POST') {
      let body = '';
      req.setEncoding('utf8');
      req.on('data', chunk => body += chunk);
      req.on('end', () => {
        assetBodies.push(body);
        res.end(assetResponse);
      });
      return;
    }
    const maintenanceRoute = req.url?.split('?',1)[0];
    if (maintenanceRoute === maintenancePath || maintenanceRoute === plansPath) {
      if (req.method !== 'POST') {
        res.end(JSON.stringify({data:{path:req.url}}));
        return;
      }
      let body = '';
      req.setEncoding('utf8');
      req.on('data', chunk => body += chunk);
      req.on('end', () => {
        maintenanceBodies.push(body);
        res.end(maintenanceRoute === plansPath ? planResponse : workResponse);
      });
      return;
    }
    if (req.url === salesReviewsPath) {
      res.end(salesReviewsResponse);
      return;
    }
    if (req.url?.split('?', 1)[0] === directoryPath) {
      res.end('{"data":{"companies":[],"people":[]}}');
      return;
    }
    if (req.url?.split('?', 1)[0] === calendarPath) {
      if (!req.url.includes('?month=')) res.writeHead(422);
      res.end('{"data":{"month":"2026-12","requests":[],"holidays":[]}}');
      return;
    }
    if (req.method === 'POST' && req.url?.split('?', 1)[0] === portalPath) {
      let body = '';
      req.setEncoding('utf8');
      req.on('data', chunk => body += chunk);
      req.on('end', () => {
        if (body !== portalBody) res.writeHead(422);
        res.end(portalResponse);
      });
      return;
    }
    if (req.method === 'PATCH' && req.url === profilePath) {
      let body = '';
      req.setEncoding('utf8');
      req.on('data', chunk => body += chunk);
      req.on('end', () => res.end(body === profileBody ? '{"data":{"version":1}}' : '{}'));
      return;
    }
    if (req.url === intakePath) {
      let body = '';
      req.setEncoding('utf8');
      req.on('data', chunk => body += chunk);
      req.on('end', () => {
        intakeBodies.push(body);
        res.end(intakeResponse);
      });
      return;
    }
    res.end('{"data":{"acknowledged":true}}');
  });
  const call = (method: string, target: string, headers: Record<string, string> = {}, body?: string) =>
    new Promise<{status: number; allow?: string; body?: string}>((resolve, reject) => {
      const req = request({host:'127.0.0.1', port:3104, method, path:target,
        headers:{Host:host, ...headers}, agent:false}, res => {
        let received = '';
        res.setEncoding('utf8');
        res.on('data', chunk => received += chunk);
        res.on('end', () => resolve({status:res.statusCode!, allow:res.headers.allow,
          ...(body === undefined ? {} : {body: received})}));
      });
      req.on('error', reject);
      req.end(body);
    });
  const verify = async (nativePolicyRead: boolean, compiled = false) => {
    seen.length = 0;
    staffBodies.length = 0;
    expect((await call('GET', path)).status).toBe(401);
    expect((await call('GET', path, {Cookie:cookie, 'x-erpx-context-user':'forged'})).status).toBe(200);
    expect((await call('HEAD', path, {Cookie:cookie})).status).toBe(200);
    const version = '3';
    expect((await call('POST', '/__erpx/apps' + path, {
      Cookie:cookie, Origin:origin, 'Idempotency-Key':'handover-key-001',
      'x-erpx-context-user':'forged', 'x-erpx-handover-version':version, 'x-erpx-private':'forged',
    })).status).toBe(200);
    expect((await call('POST', path, {Cookie:cookie, 'x-erpx-context-company':'forged'})).status).toBe(409);
    expect(await call('OPTIONS', path)).toEqual({status:204, allow:'GET, HEAD, OPTIONS, POST'});
    expect((await call('DELETE', path, {Cookie:cookie})).status).toBe(405);
    expect((await call('GET', '/__erpx/sales' + path, {Cookie:cookie})).status).toBe(404);
    expect((await call('GET', path.replace('/acme/', '/northstar/'), {Cookie:cookie})).status).toBe(404);
    expect(seen.map(({method,url}) => ({method,url}))).toEqual(
      ['GET','HEAD','POST'].map(method => ({method,url:path})),
    );
    for (const { headers } of seen) {
      expect(headers['x-erpx-context-company']).toBe('company');
      expect(headers['x-erpx-context-user']).toBe('reader');
      expect(headers['x-erpx-private']).toBeUndefined();
    }
    expect(seen[0]?.headers['x-erpx-handover-version']).toBeUndefined();
    expect(seen[2]?.headers).toMatchObject({
      origin, 'idempotency-key':'handover-key-001', 'x-erpx-handover-version':version,
    });

    seen.length = 0;
    socialBodies.length = 0;
    const body = '{"active":true}';
    const commandHeaders = {Cookie:cookie, Origin:origin, 'Content-Type':'application/json',
      'Idempotency-Key':'social-key-001', 'x-erpx-context-user':'forged'};
    for (const route of socialRoutes) {
      expect(await call('OPTIONS', route)).toEqual({status:204, allow:'OPTIONS, PUT'});
      expect(await call('GET', '/__erpx/apps' + route)).toEqual({status:405, allow:undefined});
      expect((await call('PUT', '/__erpx/sales' + route, commandHeaders, body)).status).toBe(404);
      expect((await call('PUT', route.replace('/acme/', '/northstar/'), commandHeaders, body)).status).toBe(404);
    }
    expect((await call('PUT', socialRoutes[0]!, {}, body)).status).toBe(401);
    expect((await call('PUT', socialRoutes[0]!, {
      ...commandHeaders, 'x-erpx-context-company':'forged',
    }, body)).status).toBe(409);
    expect(await call('PUT', socialRoutes[0]!, commandHeaders, body))
      .toEqual({status:200, allow:undefined, body:socialResponse});
    expect(await call('PUT', '/__erpx/apps' + socialRoutes[1]!, commandHeaders, body))
      .toEqual({status:200, allow:undefined, body:socialResponse});
    expect(socialBodies).toEqual([body, body]);
    expect(seen.map(({method,url}) => ({method,url}))).toEqual(socialRoutes.map(url => ({method:'PUT',url})));
    for (const {headers} of seen) {
      expect(headers).toMatchObject({origin, 'idempotency-key':'social-key-001',
        'x-erpx-context-company':'company', 'x-erpx-context-user':'reader', 'x-erpx-api-transport':'public'});
    }

    seen.length = 0;
    policyBodies.length = 0;
    const policyBody = '{"expectedVersion":1,"matchingMode":"required","reason":"Require receipt matching"}';
    const policyHeaders = {Cookie:cookie, Origin:origin, 'Idempotency-Key':'supplier-policy-001',
      'Content-Type':'application/json', 'x-erpx-context-user':'forged'};
    expect(await call('OPTIONS', policyPath)).toEqual({status:204, allow:'OPTIONS, POST'});
    expect((await call('PUT', policyPath, policyHeaders, policyBody)).status).toBe(405);
    for (const method of ['GET', 'HEAD']) {
      expect((await call(method, policyPath)).status).toBe(nativePolicyRead ? 200 : 405);
    }
    expect(seen.map(({method,url}) => ({method,url}))).toEqual(nativePolicyRead
      ? ['GET', 'HEAD'].map(method => ({method,url:policyPath}))
      : []);
    seen.length = 0;
    expect((await call('POST', policyPath, {}, policyBody)).status).toBe(422);
    expect((await call('POST', policyPath, {...policyHeaders, Origin:'https://foreign.example.test'}, policyBody)).status).toBe(403);
    expect((await call('POST', policyPath, {...policyHeaders, Cookie:''}, policyBody)).status).toBe(401);
    expect((await call('POST', policyPath, {...policyHeaders, 'x-erpx-context-company':'stale'}, policyBody)).status).toBe(409);
    expect((await call('POST', '/__erpx/apps' + policyPath, policyHeaders, policyBody)).status).toBe(404);
    expect((await call('POST', policyPath.replace('/acme/', '/northstar/'), policyHeaders, policyBody)).status).toBe(404);
    const scopedPolicy = policyPath.replace('/acme/', '/acme/branches/bangkok/departments/ops/');
    for (const url of [policyPath, '/__erpx/supply' + policyPath, '/__erpx/supply' + scopedPolicy]) {
      expect(await call('POST', url, policyHeaders, policyBody))
        .toEqual({status:200, allow:undefined, body:policyResponse});
    }
    expect(policyBodies).toEqual([policyBody, policyBody, policyBody]);
    expect(seen.map(({method,url}) => ({method,url}))).toEqual(
      Array.from({length:3}, () => ({method:'POST',url:policyPath})),
    );
    for (const {headers} of seen) {
      expect(headers).toMatchObject({origin, 'idempotency-key':'supplier-policy-001',
        'x-erpx-context-company':'company', 'x-erpx-context-user':'reader', 'x-erpx-context-assignment':'assignment',
        'x-erpx-context-revision':'3', 'x-erpx-context-assignment-version':'2',
        'x-erpx-context-modules':'operations,procurement', 'x-erpx-api-transport':'public'});
    }
    expect(seen[2]?.headers).toMatchObject({
      'x-erpx-workspace-branch':'bangkok', 'x-erpx-workspace-department':'ops',
    });

    seen.length = 0;
    const calendarCookie = 'erpx_session=leave-fixture';
    const calendarSelection = {
      'x-erpx-context-company':'company',
      'x-erpx-context-assignment':'assignment',
      'x-erpx-context-revision':'8',
      'x-erpx-context-assignment-version':'2',
      'x-erpx-requested-company':'company',
    };
    const scopedCalendar = calendarPath.replace('/acme/', '/acme/branches/bangkok/departments/people/');
    const calendarQuery = '?month=2026%2D12&month=unused';
    const calendarHeaders = { Cookie:calendarCookie, ...calendarSelection, 'x-erpx-private':'forged',
      'x-erpx-workspace-branch':'forged', 'x-erpx-workspace-department':'forged' };
    expect((await call('OPTIONS', calendarPath)).status).toBe(404);
    expect((await call('GET', '/__erpx/sales' + calendarPath, calendarHeaders)).status).toBe(404);
    expect((await call('GET', calendarPath.replace('/acme/', '/northstar/'), calendarHeaders)).status).toBe(404);
    expect((await call('GET', calendarPath)).status).toBe(422);
    expect((await call('GET', '/__erpx/people' + scopedCalendar + calendarQuery, calendarHeaders)).status).toBe(200);
    expect((await call('HEAD', '/__erpx/apps' + calendarPath + '/' + calendarQuery, calendarHeaders)).status).toBe(200);
    expect(seen.map(({method,url}) => [method,url])).toEqual([
      ['GET', calendarPath], ['GET', calendarPath + calendarQuery], ['HEAD', calendarPath + calendarQuery],
    ]);
    expect(seen[1]?.headers).toMatchObject({host, cookie:calendarCookie, ...calendarSelection,
      'x-erpx-workspace-branch':'bangkok', 'x-erpx-workspace-department':'people', 'x-erpx-api-transport':'public'});
    expect(seen[1]?.headers['x-erpx-private']).toBeUndefined();
    expect(seen[2]?.headers['x-erpx-workspace-branch']).toBeUndefined();
    expect(calendarContextRequests).toBe(0);
    seen.length = 0;

    const scopedDirectory = directoryPath.replace('/acme/', '/acme/branches/bangkok/departments/people/');
    const directoryQuery = '?legacy=ignored';
    expect(await call('OPTIONS', directoryPath)).toEqual({status:204, allow:'GET, HEAD, OPTIONS'});
    expect((await call('POST', directoryPath, calendarHeaders)).status).toBe(405);
    expect((await call('GET', '/__erpx/pms' + directoryPath, calendarHeaders)).status).toBe(404);
    expect((await call('GET', directoryPath.replace('/acme/', '/northstar/'), calendarHeaders)).status).toBe(404);
    expect((await call('GET', '/__erpx/sales' + scopedDirectory + directoryQuery, calendarHeaders)).status).toBe(200);
    expect((await call('HEAD', directoryPath + '/' + directoryQuery, calendarHeaders)).status).toBe(200);
    expect(seen.map(({method,url}) => [method,url])).toEqual([
      ['GET', directoryPath + directoryQuery], ['HEAD', directoryPath + directoryQuery],
    ]);
    expect(seen[0]?.headers).toMatchObject({host, cookie:calendarCookie, ...calendarSelection,
      'x-erpx-workspace-branch':'bangkok', 'x-erpx-workspace-department':'people', 'x-erpx-api-transport':'public'});
    expect(seen[0]?.headers['x-erpx-private']).toBeUndefined();
    expect(seen[1]?.headers['x-erpx-workspace-branch']).toBeUndefined();
    expect(calendarContextRequests).toBe(0);
    seen.length = 0;

    const scopedSalesReviews = salesReviewsPath.replace('/acme/', '/acme/branches/bangkok/departments/sales-ops/');
    const salesReviewsHeaders = { Cookie:cookie, Origin:origin, 'x-erpx-requested-company':'alternate-company' };
    expect(await call('OPTIONS', salesReviewsPath)).toEqual({status:204, allow:'GET, HEAD, OPTIONS'});
    expect((await call('POST', salesReviewsPath, salesReviewsHeaders)).status).toBe(405);
    expect((await call('GET', '/__erpx/apps' + salesReviewsPath, salesReviewsHeaders)).status).toBe(404);
    expect((await call('GET', salesReviewsPath.replace('/acme/', '/northstar/'), salesReviewsHeaders)).status).toBe(404);
    expect((await call('GET', salesReviewsPath + '?branch=forged')).status).toBe(401);
    expect((await call('GET', salesReviewsPath + '?branch=forged', salesReviewsHeaders)).status).toBe(422);
    expect((await call('GET', salesReviewsPath, {...salesReviewsHeaders, 'x-erpx-context-company':'forged'})).status).toBe(409);
    expect(await call('GET', '/__erpx/sales' + scopedSalesReviews, salesReviewsHeaders, '')).toEqual({
      status:200, allow:undefined, body:salesReviewsResponse,
    });
    expect((await call('HEAD', salesReviewsPath, salesReviewsHeaders)).status).toBe(200);
    expect(seen.map(({method,url}) => [method,url])).toEqual([['GET', salesReviewsPath], ['HEAD', salesReviewsPath]]);
    expect(seen[0]?.headers).toMatchObject({host, cookie, origin,
      'x-erpx-context-company':'alternate-company', 'x-erpx-context-user':'reader',
      'x-erpx-context-assignment':'assignment', 'x-erpx-context-revision':'3',
      'x-erpx-context-assignment-version':'2', 'x-erpx-workspace-branch':'bangkok',
      'x-erpx-workspace-department':'sales-ops', 'x-erpx-api-transport':'public'});
    expect(seen[0]?.headers['x-erpx-requested-company']).toBeUndefined();
    seen.length = 0;

    const financeQuery = '?chartId=book%2D2&chartId=other&future=keep';
    const financeHeaders = { Cookie:cookie, Origin:origin, 'x-erpx-requested-company':'alternate-company' };
    const scopedFinance = financeRootPath.replace('/acme/', '/acme/branches/bangkok/departments/finance-ops/');
    expect(await call('OPTIONS', financeRootPath)).toEqual({status:204, allow:'GET, HEAD, OPTIONS'});
    expect((await call('POST', financeRootPath, financeHeaders)).status).toBe(405);
    expect((await call('GET', '/__erpx/sales' + financeRootPath, financeHeaders)).status).toBe(404);
    expect((await call('GET', financeRootPath.replace('/acme/', '/northstar/'), financeHeaders)).status).toBe(404);
    expect((await call('GET', financeRootPath + financeQuery)).status).toBe(401);
    expect((await call('GET', financeRootPath, {...financeHeaders, 'x-erpx-context-company':'forged'})).status).toBe(409);
    expect(await call('GET', '/__erpx/finance' + scopedFinance + financeQuery, financeHeaders, '')).toEqual({
      status:200, allow:undefined, body:financeRootResponse,
    });
    expect((await call('HEAD', '/__erpx/finance' + financeRootPath + '/' + financeQuery, financeHeaders)).status).toBe(200);
    expect((await call('GET', financeRootPath, financeHeaders)).status).toBe(200);
    expect(seen.map(({method,url}) => [method,url])).toEqual([
      ['GET', financeRootPath + financeQuery], ['HEAD', financeRootPath + financeQuery], ['GET', financeRootPath],
    ]);
    expect(seen[0]?.headers).toMatchObject({host, cookie, origin,
      'x-erpx-context-company':'alternate-company', 'x-erpx-context-user':'reader',
      'x-erpx-context-assignment':'assignment', 'x-erpx-context-revision':'3',
      'x-erpx-context-assignment-version':'2', 'x-erpx-workspace-branch':'bangkok',
      'x-erpx-workspace-department':'finance-ops', 'x-erpx-api-transport':'public'});
    expect(seen[0]?.headers['x-erpx-requested-company']).toBeUndefined();
    expect(seen[1]?.headers['x-erpx-workspace-branch']).toBeUndefined();
    seen.length = 0;

    const costSourcesQuery = '?%70rojectId=project%2Fone+two&projectId=ignored&future=keep';
    const scopedCostSources = financeCostSourcesPath.replace('/acme/', '/acme/branches/bangkok/departments/finance-ops/');
    expect(await call('OPTIONS', financeCostSourcesPath)).toEqual({status:204, allow:'GET, HEAD, OPTIONS, POST'});
    expect((await call('PATCH', financeCostSourcesPath, financeHeaders)).status).toBe(405);
    expect(directHoldingResourceRoute(financeCostSourcesPath + costSourcesQuery, 'POST')).toBeUndefined();
    expect((await call('GET', financeCostSourcesPath + costSourcesQuery)).status).toBe(401);
    expect((await call('GET', financeCostSourcesPath.replace('/acme/', '/northstar/'), financeHeaders)).status).toBe(404);
    expect((await call('GET', '/__erpx/apps' + financeCostSourcesPath, financeHeaders)).status).toBe(404);
    for (const method of ['GET', 'POST', 'OPTIONS']) {
      expect((await call(method, financeCostSourcesAlias, financeHeaders)).status).toBe(404);
      expect((await call(method, '/__erpx/sales' + financeCostSourcesPath + '/%62rowser-ingress', financeHeaders)).status).toBe(404);
    }
    const expectedCostSources = {status:200, allow:undefined, body:financeCostSourcesResponse};
    expect((await call('GET', '/__erpx/finance' + scopedCostSources + costSourcesQuery,
      {...financeHeaders, 'x-erpx-workspace-branch':'forged'})).status).toBe(409);
    expect(await call('GET', '/__erpx/finance' + scopedCostSources + costSourcesQuery,
      {...financeHeaders, 'x-erpx-api-transport':'forged'}, ''))
      .toEqual(expectedCostSources);
    expect(await call('GET', '/__erpx/sales' + financeCostSourcesPath + '/legacy-tail' + costSourcesQuery, financeHeaders, ''))
      .toEqual(expectedCostSources);
    expect(await call('HEAD', '/__erpx/finance' + financeCostSourcesPath + '/' + costSourcesQuery, financeHeaders, ''))
      .toEqual({status:200, allow:undefined, body:''});
    expect(await call('GET', financeCostSourcesPath, {Cookie:cookie}, '')).toEqual(expectedCostSources);
    expect(seen.map(({method,url}) => [method,url])).toEqual([
      ['GET', financeCostSourcesAlias + costSourcesQuery], ['GET', financeCostSourcesAlias + costSourcesQuery],
      ['HEAD', financeCostSourcesAlias + costSourcesQuery], ['GET', financeCostSourcesAlias],
    ]);
    expect(seen[0]?.headers).toMatchObject({host, cookie,
      'x-erpx-context-company':'alternate-company', 'x-erpx-context-user':'reader',
      'x-erpx-context-assignment':'assignment', 'x-erpx-context-revision':'3',
      'x-erpx-context-assignment-version':'2', 'x-erpx-workspace-branch':'bangkok',
      'x-erpx-workspace-department':'finance-ops', 'x-erpx-api-transport':'public'});
    expect(seen[1]?.headers['x-erpx-workspace-branch']).toBeUndefined();
    expect(seen[3]?.headers.origin).toBeUndefined();
    seen.length = 0;
    if (compiled) {
      expect((await call('POST', financeCostSourcesPath + costSourcesQuery, financeHeaders, '{}')).status).toBe(404);
      expect(seen.map(({method,url}) => [method,url])).toEqual([['POST', financeCostSourcesPath + costSourcesQuery]]);
      seen.length = 0;
    }

    customerAccessBodies.length = 0;
    const customerReadHeaders = {Cookie:cookie, 'x-erpx-requested-company':'alternate-company'};
    const customerCommandHeaders = {...customerReadHeaders, Origin:origin,
      'Idempotency-Key':'customer-access-001','Content-Type':'text/plain'};
    const scopedCustomerAccess = customerAccessPath.replace('/acme/', '/acme/branches/bangkok/departments/sales-ops/');
    expect(await call('OPTIONS', customerAccessPath)).toEqual({status:204, allow:'GET, HEAD, OPTIONS, POST'});
    expect(await call('PATCH', customerAccessPath)).toEqual({status:405, allow:undefined});
    expect((await call('GET', '/__erpx/finance' + customerAccessPath, customerReadHeaders)).status).toBe(404);
    expect((await call('GET', customerAccessPath.replace('/acme/', '/northstar/'), customerReadHeaders)).status).toBe(404);
    for (const privatePath of [customerBrowserPath, customerAccessPath + '/sources',
      customerAccessPath + '/binding-1/detail-history', customerAccessPath + '/binding-1/invitations',
      customerAccessPath + '/command-plan']) {
      expect((await call('GET', privatePath, customerReadHeaders)).status).toBe(404);
      expect((await call('POST', '/__erpx/sales' + privatePath, customerCommandHeaders, customerAccessCommand)).status).toBe(404);
    }
    expect(await call('POST', customerAccessPath, {}, customerAccessCommand))
      .toEqual({status:403, allow:undefined, body:'{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}'});
    expect((await call('POST', customerAccessPath, {...customerCommandHeaders, Origin:'https://foreign.example.test'}, customerAccessCommand)).status).toBe(403);
    expect(await call('POST', customerAccessPath, {Origin:origin}, customerAccessCommand))
      .toEqual({status:422, allow:undefined, body:'{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}'});
    expect((await call('POST', customerAccessPath, {Origin:origin, 'Idempotency-Key':'customer-access-001'}, customerAccessCommand)).status).toBe(401);
    expect((await call('GET', customerAccessPath + '?invalid=1')).status).toBe(401);
    expect((await call('POST', customerAccessPath, {...customerCommandHeaders, 'x-erpx-context-company':'forged'}, customerAccessCommand)).status).toBe(409);
    expect(seen).toHaveLength(0);
    expect(await call('GET', '/__erpx/sales' + scopedCustomerAccess,
      {...customerReadHeaders, 'x-erpx-api-transport':'forged', 'x-erpx-private':'forged'}, ''))
      .toEqual({status:200, allow:undefined, body:customerAccessSources});
    expect(await call('HEAD', '/__erpx/sales' + customerAccessPath + '/', customerReadHeaders, ''))
      .toEqual({status:200, allow:undefined, body:''});
    expect(await call('GET', customerAccessPath + '?invalid=%31', customerReadHeaders, ''))
      .toEqual({status:422, allow:undefined, body:'{"error":{"code":"CUSTOMER_ACCESS_SOURCES_REQUEST_INVALID"}}'});
    expect(await call('POST', customerAccessPath + '?ignored=1', customerCommandHeaders, customerAccessCommand))
      .toEqual({status:200, allow:undefined, body:customerAccessReply});
    expect(customerAccessBodies).toEqual([customerAccessCommand]);
    expect(seen.map(({method,url}) => [method,url])).toEqual([
      ['GET',customerBrowserPath], ['HEAD',customerBrowserPath],
      ['GET',customerBrowserPath + '?invalid=%31'], ['POST',customerBrowserPath],
    ]);
    for (const {headers} of seen) {
      expect(headers).toMatchObject({host,cookie,'x-erpx-context-company':'alternate-company',
        'x-erpx-context-user':'reader','x-erpx-context-assignment':'assignment',
        'x-erpx-context-revision':'3','x-erpx-context-assignment-version':'2','x-erpx-api-transport':'public'});
      expect(headers['x-erpx-private']).toBeUndefined();
      expect(headers['x-erpx-requested-company']).toBeUndefined();
    }
    expect(seen[0]?.headers).toMatchObject({'x-erpx-workspace-branch':'bangkok','x-erpx-workspace-department':'sales-ops'});
    expect(seen[3]?.headers).toMatchObject({origin,'content-type':'application/json','idempotency-key':'customer-access-001'});
    seen.length = 0;

    assetBodies.length = 0;
    const assetHeaders = {Cookie:cookie, 'Idempotency-Key':'asset-place-001',
      'Content-Type':'text/plain', 'x-erpx-requested-company':'alternate-company'};
    const scopedAssets = assetsPath.replace('/acme/', '/acme/branches/bangkok/departments/asset-ops/');
    expect(await call('OPTIONS', assetsPath)).toEqual({status:204, allow:'OPTIONS, POST'});
    for (const method of ['GET', 'HEAD', 'PUT', 'PATCH', 'DELETE']) {
      const result = await call(method, assetsPath, assetHeaders);
      if (compiled && method === 'GET') {
        expect(result).toMatchObject({status:200});
        seen.length = 0;
      } else {
        expect(result).toEqual({status:405, allow:undefined});
      }
    }
    expect(await call('POST', '/__erpx/finance' + assetsPath, assetHeaders, assetCommand))
      .toMatchObject({status:404});
    expect(await call('POST', assetsPath.replace('/acme/', '/northstar/'), assetHeaders, assetCommand))
      .toMatchObject({status:404});
    expect(await call('POST', assetsPath, {...assetHeaders, Origin:'https://unregistered.example'}, assetCommand))
      .toEqual({status:403, allow:undefined, body:'{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}'});
    expect(await call('POST', assetsPath, {}, assetCommand))
      .toEqual({status:422, allow:undefined, body:'{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}'});
    expect(await call('POST', assetsPath, {'Idempotency-Key':'asset-place-001'}, assetCommand))
      .toEqual({status:401, allow:undefined, body:'{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}'});
    expect(await call('POST', assetsPath, {...assetHeaders, 'x-erpx-context-assignment':'stale'}, assetCommand))
      .toMatchObject({status:409});
    expect(seen).toHaveLength(0);
    expect(await call('POST', '/__erpx/assets' + scopedAssets + '?legacy=ignored',
      {...assetHeaders, Origin:origin, 'x-erpx-private':'forged', 'x-erpx-api-transport':'private'}, assetCommand))
      .toEqual({status:200, allow:undefined, body:assetResponse});
    expect(await call('POST', '/__erpx/assets' + assetsPath + '/', assetHeaders, assetCommand))
      .toEqual({status:200, allow:undefined, body:assetResponse});
    expect(await call('POST', assetsPath, assetHeaders, assetCommand))
      .toEqual({status:200, allow:undefined, body:assetResponse});
    expect(assetBodies).toEqual([assetCommand, assetCommand, assetCommand]);
    expect(seen.map(({method,url}) => [method,url])).toEqual([
      ['POST', assetsPath], ['POST', assetsPath], ['POST', assetsPath],
    ]);
    expect(seen[0]?.headers).toMatchObject({host,cookie,origin,
      'idempotency-key':'asset-place-001', 'content-type':'application/json',
      'x-erpx-context-company':'alternate-company', 'x-erpx-context-user':'reader',
      'x-erpx-context-assignment':'assignment', 'x-erpx-context-revision':'3',
      'x-erpx-context-assignment-version':'2', 'x-erpx-workspace-branch':'bangkok',
      'x-erpx-workspace-department':'asset-ops', 'x-erpx-api-transport':'public'});
    expect(seen[0]?.headers['x-erpx-private']).toBeUndefined();
    expect(seen[0]?.headers['x-erpx-requested-company']).toBeUndefined();
    expect(seen[1]?.headers.origin).toBeUndefined();
    expect(seen[1]?.headers['x-erpx-workspace-branch']).toBeUndefined();
    seen.length = 0;

    for (const [route, command, reply] of [
      [maintenancePath,workCommand,workResponse], [plansPath,planCommand,planResponse],
    ]) {
      maintenanceBodies.length = 0;
      const readHeaders = {Cookie:cookie, 'x-erpx-requested-company':'alternate-company'};
      const commandHeaders = {...readHeaders, 'Idempotency-Key':'maintenance-command-001', 'Content-Type':'text/plain'};
      const scoped = route!.replace('/acme/', '/acme/branches/bangkok/departments/asset-ops/');
      const direct = route!;
      const selected = direct + '?id=one%2Btwo%20three';
      expect(await call('GET', '/__erpx/assets' + scoped + '?ignored=1&%69d=one%2Btwo+three&id=second',
        {...readHeaders, 'x-erpx-maintenance-presentation':'forged'}, ''))
        .toEqual({status:200, allow:undefined, body:JSON.stringify({data:{path:selected}})});
      expect(await call('HEAD', '/__erpx/assets' + direct + '/?id=&id=second', readHeaders, ''))
        .toEqual({status:200, allow:undefined, body:''});
      expect(await call('OPTIONS', direct)).toEqual({status:204, allow:'GET, HEAD, OPTIONS, POST'});
      expect(await call('PATCH', direct)).toEqual({status:405, allow:undefined});
      expect(await call('GET', '/__erpx/finance' + direct, readHeaders)).toMatchObject({status:404});
      expect(await call('POST', direct.replace('/acme/', '/northstar/'), commandHeaders, command)).toMatchObject({status:404});
      expect(await call('GET', direct)).toMatchObject({status:401});
      expect(await call('POST', direct, {Origin:'https://unregistered.example'}, command))
        .toEqual({status:403, allow:undefined, body:'{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}'});
      expect(await call('POST', direct, {}, command))
        .toEqual({status:422, allow:undefined, body:'{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}'});
      expect(await call('POST', direct, {'Idempotency-Key':'maintenance-command-001'}, command))
        .toEqual({status:401, allow:undefined, body:'{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}'});
      expect(await call('POST', direct, {...commandHeaders, 'x-erpx-context-assignment':'stale'}, command))
        .toMatchObject({status:409});
      expect(seen.map(({method,url}) => [method,url])).toEqual([['GET',selected], ['HEAD',direct]]);
      expect(await call('POST', '/__erpx/assets' + scoped + '?legacy=ignored',
        {...commandHeaders, Origin:origin, 'x-erpx-private':'forged', 'x-erpx-api-transport':'private'}, command))
        .toEqual({status:200, allow:undefined, body:reply});
      expect(await call('POST', '/__erpx/assets' + direct + '/', commandHeaders, command))
        .toEqual({status:200, allow:undefined, body:reply});
      expect(maintenanceBodies).toEqual([command, command]);
      expect(seen.map(({method,url}) => [method,url])).toEqual([
        ['GET',selected], ['HEAD',direct], ['POST',direct], ['POST',direct],
      ]);
      for (const {headers} of seen) {
        expect(headers).toMatchObject({host,cookie,'x-erpx-context-company':'alternate-company',
          'x-erpx-context-user':'reader','x-erpx-context-assignment':'assignment',
          'x-erpx-context-revision':'3','x-erpx-context-assignment-version':'2',
          'x-erpx-api-transport':'public'});
        expect(headers['x-erpx-private']).toBeUndefined();
        expect(headers['x-erpx-maintenance-presentation']).toBeUndefined();
      }
      for (const {headers} of seen.slice(2)) {
        expect(headers).toMatchObject({origin,'idempotency-key':'maintenance-command-001',
          'content-type':'application/json'});
      }
      for(const index of [0,2]) {
        expect(seen[index]?.headers).toMatchObject({
          'x-erpx-workspace-branch':'bangkok','x-erpx-workspace-department':'asset-ops',
        });
      }
      expect(seen[1]?.headers['x-erpx-workspace-branch']).toBeUndefined();
      seen.length = 0;
    }

    agentBodies.length = 0;
    const agentQuery = '?view=%65vidence&view=workspace&future=keep';
    const agentHeaders = { Cookie:cookie, Origin:origin, 'x-erpx-requested-company':'alternate-company' };
    const scopedAgent = agentPath.replace('/acme/', '/acme/branches/bangkok/departments/admin-ops/');
    const agentPostHeaders = {...agentHeaders, 'Idempotency-Key':'agent-key-001', 'Content-Type':'application/json'};
    expect(await call('OPTIONS', agentPath)).toEqual({status:204, allow:'GET, HEAD, OPTIONS, POST'});
    expect((await call('DELETE', agentPath, agentHeaders)).status).toBe(405);
    expect((await call('GET', '/__erpx/sales' + agentPath, agentHeaders)).status).toBe(404);
    expect((await call('GET', agentPath.replace('/acme/', '/northstar/'), agentHeaders)).status).toBe(404);
    expect((await call('GET', agentPath + agentQuery)).status).toBe(401);
    expect((await call('POST', agentPath, {...agentPostHeaders, Origin:'https://unregistered.example'}, agentCommand)).status).toBe(403);
    expect((await call('POST', agentPath, agentHeaders, agentCommand)).status).toBe(422);
    expect((await call('POST', agentPath, {...agentPostHeaders, 'x-erpx-context-company':'forged'}, agentCommand)).status).toBe(409);
    expect(await call('GET', '/__erpx/admin' + scopedAgent + agentQuery, agentHeaders, '')).toEqual({
      status:200, allow:undefined, body:agentEvidence,
    });
    expect((await call('HEAD', '/__erpx/admin' + agentPath + '/' + agentQuery, agentHeaders)).status).toBe(200);
    expect(await call('POST', agentPath, agentPostHeaders, agentCommand)).toEqual({
      status:200, allow:undefined, body:'{"data":{"id":"agent-1","state":"retired"}}',
    });
    expect(agentBodies).toEqual([agentCommand]);
    expect(seen.map(({method,url}) => [method,url])).toEqual([
      ['GET', agentPath + agentQuery], ['HEAD', agentPath + agentQuery], ['POST', agentPath],
    ]);
    expect(seen[0]?.headers).toMatchObject({host, cookie, origin,
      'x-erpx-context-company':'alternate-company', 'x-erpx-context-user':'reader',
      'x-erpx-context-assignment':'assignment', 'x-erpx-context-revision':'3',
      'x-erpx-context-assignment-version':'2', 'x-erpx-workspace-branch':'bangkok',
      'x-erpx-workspace-department':'admin-ops', 'x-erpx-api-transport':'public'});
    expect(seen[2]?.headers).toMatchObject({host, cookie, origin, 'idempotency-key':'agent-key-001'});
    expect(seen[2]?.headers['x-erpx-requested-company']).toBeUndefined();
    seen.length = 0;

    const staffHeaders = {Cookie:cookie, Origin:origin, 'x-erpx-requested-company':'alternate-company'};
    const scopedStaff = staffPath.replace('/acme/', '/acme/branches/bangkok/departments/admin-ops/');
    expect(await call('OPTIONS', staffPath)).toEqual({status:204, allow:'GET, HEAD, OPTIONS, POST'});
    expect((await call('DELETE', staffPath, staffHeaders)).status).toBe(405);
    expect((await call('GET', '/__erpx/finance' + staffPath, staffHeaders)).status).toBe(404);
    expect((await call('GET', staffPath.replace('/acme/', '/northstar/'), staffHeaders)).status).toBe(404);
    expect((await call('GET', staffPath)).status).toBe(401);
    expect((await call('GET', staffPath, {...staffHeaders, 'x-erpx-context-revision':'2'})).status).toBe(409);
    expect((await call('POST', staffPath + '/%61pproval/task-1/reroute', staffHeaders, staffCommand)).status).toBe(404);
    expect(await call('GET', '/__erpx/projects' + scopedStaff + '?id=ignored&%70rojectId=one+two&projectId=ignored',
      {...staffHeaders, 'x-erpx-api-transport':'private'}, '')).toEqual({status:200, allow:undefined, body:staffResponse});
    expect((await call('HEAD', '/__erpx/projects' + staffPath + '?projectId=&projectId=ignored', staffHeaders)).status).toBe(200);
    expect(await call('POST', '/__erpx/apps' + scopedStaff + '/task%201/transition?projectId=ignored',
      {...staffHeaders, 'Content-Type':'text/plain', 'Idempotency-Key':'staff-transition-001'}, staffCommand)).toEqual({
      status:200, allow:undefined, body:staffResponse,
    });
    expect(staffBodies).toEqual([staffCommand]);
    expect(seen.map(({method,url}) => [method,url])).toEqual([
      ['GET', staffPath + '?projectId=one%20two'], ['HEAD', staffPath], ['POST', staffPath + '/task%201/transition'],
    ]);
    expect(seen[0]?.headers).toMatchObject({host, cookie, origin,
      'x-erpx-context-company':'alternate-company', 'x-erpx-context-assignment':'assignment',
      'x-erpx-context-revision':'3', 'x-erpx-context-assignment-version':'2',
      'x-erpx-workspace-branch':'bangkok', 'x-erpx-workspace-department':'admin-ops', 'x-erpx-api-transport':'public'});
    expect(seen[2]?.headers).toMatchObject({'content-type':'application/json', 'idempotency-key':'staff-transition-001'});
    seen.length = 0;

    const withdrawHeaders = {Cookie:cookie, Origin:origin, 'Content-Type':'application/json',
      'Idempotency-Key':'files-withdraw:001', 'x-erpx-requested-company':'alternate-company'};
    const scopedWithdrawal = withdrawalPath.replace('/acme/', '/acme/branches/bangkok/departments/admin-ops/');
    expect(await call('OPTIONS', withdrawalPath)).toEqual({status:204, allow:'OPTIONS, POST'});
    expect((await call('GET', withdrawalPath)).status).toBe(405);
    expect((await call('POST', withdrawalPath, {Cookie:cookie}, withdrawalBody)).status).toBe(422);
    expect((await call('POST', withdrawalPath, {...withdrawHeaders, Origin:'https://unregistered.example'}, withdrawalBody)).status).toBe(403);
    expect((await call('POST', withdrawalPath, {'Idempotency-Key':'files-withdraw:001'}, withdrawalBody)).status).toBe(401);
    expect((await call('POST', '/__erpx/booking' + withdrawalPath, withdrawHeaders, withdrawalBody)).status).toBe(404);
    expect((await call('POST', withdrawalPath.replace('/acme/', '/northstar/'), withdrawHeaders, withdrawalBody)).status).toBe(404);
    expect((await call('POST', withdrawalPath, {...withdrawHeaders, 'x-erpx-context-company':'forged'}, withdrawalBody)).status).toBe(409);
    expect(await call('POST', '/__erpx/pms' + scopedWithdrawal + '?ignored=1',
      {...withdrawHeaders, 'Content-Type':'text/plain', 'x-erpx-withdraw-rendered':'1'}, withdrawalBody)).toEqual({
      status:200, allow:undefined, body:withdrawalReply,
    });
    expect(await call('POST', '/__erpx/pms' + scopedWithdrawal, {...withdrawHeaders,
      'x-erpx-context-company':'alternate-company','x-erpx-context-assignment':'assignment',
      'x-erpx-context-revision':'3','x-erpx-context-assignment-version':'2'}, withdrawalBody)).toEqual({
      status:200, allow:undefined, body:withdrawalReply,
    });
    expect(seen.map(({method,url}) => [method,url])).toEqual([['POST', withdrawalPath],['POST', withdrawalPath]]);
    expect(seen[0]?.headers['x-erpx-withdraw-rendered']).toBeUndefined();
    expect(seen[1]?.headers['x-erpx-withdraw-rendered']).toBe('1');
    expect(seen[0]?.headers).toMatchObject({host,cookie,origin,
      'idempotency-key':'files-withdraw:001','content-type':'application/json',
      'x-erpx-context-company':'alternate-company',
      'x-erpx-workspace-branch':'bangkok','x-erpx-workspace-department':'admin-ops','x-erpx-api-transport':'public'});
    seen.length = 0;

    const portalCookie = 'erpx_session=portal-fixture';
    const portalHeaders = { Cookie:portalCookie, Origin:origin, 'Idempotency-Key':'portal-ack-0001',
      'Content-Type':'application/json', 'x-erpx-context-user':'forged' };
    expect(await call('OPTIONS', portalPath)).toEqual({status:404, allow:undefined});
    expect((await call('GET', portalPath)).status).toBe(404);
    expect((await call('POST', '/__erpx/sales' + portalPath, portalHeaders, portalBody)).status).toBe(404);
    expect((await call('POST', portalPath.replace('/acme/', '/northstar/'), portalHeaders, portalBody)).status).toBe(404);
    expect(await call('POST', '/__erpx/portal' + portalPath + '?preserve=1', portalHeaders, portalBody))
      .toEqual({status:200, allow:undefined, body:portalResponse});
    expect(seen).toHaveLength(1);
    expect(seen[0]).toMatchObject({url:portalPath + '?preserve=1', method:'POST', headers:{
      host, origin, cookie:portalCookie, 'idempotency-key':'portal-ack-0001', 'x-erpx-api-transport':'public',
    }});
    expect(seen[0]?.headers['x-erpx-context-user']).toBeUndefined();
    expect(portalContextRequests).toBe(0);

    seen.length = 0;
    const profileHeaders = { Cookie: cookie, 'Idempotency-Key': 'profile-change-01', 'Content-Type': 'application/json',
      'x-erpx-context-user': 'forged' };
    expect(await call('OPTIONS', profilePath)).toEqual({status:204, allow:'OPTIONS, PATCH'});
    expect((await call('PUT', profilePath, profileHeaders, profileBody)).status).toBe(405);
    expect((await call('PATCH', profilePath, {...profileHeaders, Origin:'https://foreign.example.test'}, profileBody)).status).toBe(403);
    expect((await call('PATCH', profilePath, {...profileHeaders, 'x-erpx-context-company':'stale'}, profileBody)).status).toBe(409);
    expect((await call('PATCH', '/__erpx/sales' + profilePath + '?legacy=ignored', profileHeaders, profileBody)).body)
      .toBe('{"data":{"version":1}}');
    expect(seen).toHaveLength(1);
    expect(seen[0]).toMatchObject({url:profilePath, method:'PATCH', headers:{
      'idempotency-key':'profile-change-01', 'x-erpx-api-transport':'public', 'x-erpx-context-user':'reader',
      'x-erpx-context-company':'company', 'x-erpx-context-revision':'3', 'x-erpx-context-assignment-version':'2',
    }});

    seen.length = 0;
    intakeBodies.length = 0;
    const selection = {'x-erpx-context-company':'company', 'x-erpx-context-assignment':'assignment',
      'x-erpx-context-revision':'3', 'x-erpx-context-assignment-version':'2'};
    const intakeHeaders = {Cookie:cookie, Origin:origin, ...selection, 'x-erpx-context-user':'forged'};
    expect(await call('OPTIONS', intakePath)).toEqual({status:204, allow:'GET, HEAD, OPTIONS, POST'});
    expect((await call('PUT', intakePath, intakeHeaders)).status).toBe(405);
    expect((await call('GET', intakePath, {...intakeHeaders, Origin:''})).status).toBe(403);
    expect((await call('HEAD', intakePath, {...intakeHeaders, Origin:'https://foreign.example.test'})).status).toBe(403);
    expect((await call('GET', intakePath, {...intakeHeaders, Cookie:''})).status).toBe(401);
    for (const name of Object.keys(selection)) {
      const omitted: Record<string,string> = {...intakeHeaders};
      delete omitted[name];
      expect((await call('GET', intakePath, omitted)).status).toBe(409);
    }
    expect((await call('HEAD', intakePath, {...intakeHeaders, 'x-erpx-context-revision':'2'})).status).toBe(409);
    expect((await call('POST', intakePath, intakeHeaders, intakeBody)).status).toBe(422);
    expect((await call('POST', intakePath, {...intakeHeaders, Cookie:'x'.repeat(8193),
      'Idempotency-Key':'guided-intake-001'}, intakeBody)).status).toBe(431);
    expect((await call('GET', '/__erpx/booking' + intakePath, intakeHeaders)).status).toBe(404);
    expect((await call('GET', intakePath.replace('/acme/', '/northstar/'), intakeHeaders)).status).toBe(404);
    expect((await call('GET', intakePath + '?unused=' + 'x'.repeat(2800), intakeHeaders)).status).toBe(200);
    expect((await call('HEAD', '/__erpx/apps' + intakePath, intakeHeaders)).status).toBe(200);
    const scopedIntake = intakePath.replace('/acme/', '/acme/branches/bangkok/departments/ops/');
    expect(await call('POST', '/__erpx/supply' + scopedIntake + '?ignored=true',
      {...intakeHeaders, 'Idempotency-Key':'guided-intake-001'}, intakeBody))
      .toEqual({status:200, allow:undefined, body:intakeResponse});
    expect(intakeBodies).toEqual(['', '', intakeBody]);
    expect(seen.map(({method,url}) => ({method,url}))).toEqual(
      ['GET', 'HEAD', 'POST'].map(method => ({method,url:intakePath})),
    );
    for (const {headers} of seen) {
      expect(headers).toMatchObject({...selection, origin, cookie,
        'x-erpx-context-user':'reader', 'x-erpx-api-transport':'public'});
    }
    expect(seen[2]?.headers).toMatchObject({'idempotency-key':'guided-intake-001',
      'x-erpx-workspace-branch':'bangkok', 'x-erpx-workspace-department':'ops'});
  };

  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({name:'erpx'}));
    await new Promise<void>((resolve, reject) => {
      upstream.once('error', reject);
      upstream.listen(0, '127.0.0.1', resolve);
    });
    const address = upstream.address();
    if (!address || typeof address === 'string') throw new Error('FIXTURE_LISTENER_MISSING');
    const developmentOptions = {
      root, node:process.execPath, port:3104, preview:false, fallback:null,
      environment:{NODE_ENV:'development', ERPX_ENVIRONMENT:'local', ERPX_PRODUCT_ENVIRONMENT:'development',
        ERPX_HOLDING_ROUTING:'enabled', ERPX_DEV_NATIVE_API:`http://127.0.0.1:${address.port}`},
      settings:() => ({version:1, activeApps:['apps','sales','supply'], maxApps:1, idleMinutes:10,
        bundlers:{}, defaultBundler:'webpack'}),
    } satisfies Parameters<typeof startWorkspaceGateway>[0];
    const development = await startWorkspaceGateway(developmentOptions);
    try { await verify(false); } finally { await development.close(); }
    const readRoot = join(root, 'native-policy-read');
    await mkdir(readRoot);
    await writeFile(join(readRoot, 'package.json'), JSON.stringify({name:'erpx'}));
    const developmentWithRead = await startWorkspaceGateway({
      ...developmentOptions, root:readRoot,
      environment:{...developmentOptions.environment, ERPX_DEV_NATIVE_PATHS:
        ['GET', 'HEAD'].map(method => `${host}|${method}|${policyPath}`).join(',')},
    });
    try { await verify(true); } finally { await developmentWithRead.close(); }
    const { startCompiledWorkspaceGateway } = await import('../../../scripts/local/compiled-workspace-gateway');
    const config = compiledRouting();
    const release = await startCompiledWorkspaceGateway({
      ...config, hosts:{...config.hosts, [host]:'apps'}, api:address.port,
    }, 3104);
    try { await verify(true, true); } finally { await release.close(); }
  } finally {
    await new Promise<void>(resolve => upstream.close(() => resolve()));
    await rm(root, {recursive:true, force:true});
  }
}, 20000);

it('routes retired Holding entries and their transport aliases directly to Axum', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-native-selector-')));
  const timePreference = '/api/v1/account/time-preference';
  const workspacePreference = '/api/v1/workspace-preference';
  const upstream = createServer((req, res) => {
    if (req.url === workspacePreference) {
      res.end(JSON.stringify({
        path: req.url, company: req.headers['x-erpx-context-company'], revision: req.headers['x-erpx-context-revision'],
        user: req.headers['x-erpx-context-user'], branch: req.headers['x-erpx-workspace-branch'],
      }));
      return;
    }
    if (req.url?.startsWith('/internal/session-context?')) {
      if (req.headers['x-erpx-workspace-branch'] === 'bangkok' && req.headers['x-erpx-workspace-department'] === 'ops') {
        res.writeHead(200, {'Content-Type': 'application/json'});
        res.end(JSON.stringify({data: {companyId: 'company', assignmentId: 'holding-assignment', revision: 3, assignmentVersion: 2}}));
        return;
      }
      res.writeHead(403, {'Content-Type': 'application/json'});
      res.end('{"error":{"code":"FORBIDDEN","message":"Unavailable to the current role."}}');
      return;
    }
    if (req.headers['x-erpx-workspace-branch'] || req.headers['x-erpx-workspace-department']) {
      res.end(JSON.stringify({path: req.url, branch: req.headers['x-erpx-workspace-branch'], department: req.headers['x-erpx-workspace-department']}));
      return;
    }
    res.end(req.url);
  });
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    await new Promise<void>(done => upstream.listen(0, '127.0.0.1', done));
    const address = upstream.address();
    if (!address || typeof address === 'string') throw new Error('FIXTURE_LISTENER_MISSING');
    const host = 'acme.jesadakorn.com';
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      environment: { NODE_ENV: 'development', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${address.port}` },
      settings: () => ({ version: 1, activeApps: ['apps', 'supply'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }),
    });
    expect(await get(3104, host, '/__erpx/apps' + timePreference)).toEqual({status:200, body:timePreference});
    expect(await get(3104, 'account-dev-erpx.jesadakorn.com', timePreference)).toEqual({status:200, body:timePreference});
    expect((await get(3104, host, '/__erpx/account' + timePreference)).status).toBe(404);
    expect((await get(3104, host, '/__erpx/sales' + timePreference)).status).toBe(404);
    expect((await get(3104, 'account-dev-erpx.jesadakorn.com', workspacePreference)).status).toBe(404);
    expect((await get(3104, host, workspacePreference)).status).toBe(405);
    const preference = await new Promise<{status:number;body:string}>((done,reject) => {
      const req = request({host:'127.0.0.1', port:3104, path:'/__erpx/apps' + workspacePreference, method:'POST',
        headers:{Host:host, Cookie:'erpx_session=fixture', 'x-erpx-context-company':'captured-company',
          'x-erpx-context-revision':'2', 'x-erpx-context-user':'forged', 'x-erpx-workspace-branch':'forged'}}, res => {
        let body = '';
        res.setEncoding('utf8');
        res.on('data', chunk => body += chunk);
        res.once('end', () => done({status:res.statusCode!, body}));
      });
      req.once('error', reject);
      req.end('{}');
    });
    expect(preference.status).toBe(200);
    expect(JSON.parse(preference.body)).toEqual({path:workspacePreference, company:'captured-company', revision:'2'});
    const path = '/api/v1/holdings/acme/records/case?cursor=a%2Fb';
    expect(await get(3104, host, path)).toEqual({ status: 200, body: path });
    expect(await get(3104, host, `/__erpx/apps${path}`)).toEqual({ status: 200, body: path });
    const record = '/api/v1/holdings/acme/records/support/rec%3Asupport';
    expect(await get(3104, host, `/__erpx/apps${record}?view=mention`)).toEqual({ status: 200, body: record });
    expect((await get(3104, host, `/__erpx/sales${path}`)).status).toBe(404);
    expect((await get(3104, host, path.replace('/acme/', '/northstar/'))).status).toBe(404);
    const scoped = record.replace('/acme/', '/acme/branches/bangkok/departments/ops/');
    const scopedResponse = await new Promise<{status: number; body: string}>((done, reject) => {
      const req = request({host: '127.0.0.1', port: 3104, path: `/__erpx/apps${scoped}`,
        headers: {Host: host, Cookie: 'erpx_session=fixture', 'x-erpx-workspace-branch': 'forged'}}, res => {
        let body = '';
        res.setEncoding('utf8');
        res.on('data', chunk => body += chunk);
        res.once('end', () => done({status: res.statusCode ?? 0, body}));
      });
      req.once('error', reject);
      req.end();
    });
    expect(scopedResponse.status).toBe(200);
    expect(JSON.parse(scopedResponse.body)).toEqual({path: record, branch: 'bangkok', department: 'ops'});
    const navigation = '/api/v1/holdings/acme/branches/bangkok/departments/ops/navigation';
    const headers = {'x-erpx-context-company': 'company', 'x-erpx-context-assignment': 'holding-assignment',
      'x-erpx-context-revision': '3', 'x-erpx-context-assignment-version': '2'};
    const markRead = (selection: Record<string, string>) => new Promise<{status: number; body: string}>((done, reject) => {
      const req = request({host: '127.0.0.1', port: 3104, path: '/__erpx/apps' + navigation, method: 'POST',
        headers: {Host: host, Cookie: 'erpx_session=fixture', ...selection}}, res => {
        let body = '';
        res.setEncoding('utf8');
        res.on('data', chunk => body += chunk);
        res.once('end', () => done({status: res.statusCode!, body}));
      });
      req.once('error', reject);
      req.end('{"action":"read-home"}');
    });
    expect(await markRead(headers)).toEqual({
      status: 200,
      body: JSON.stringify({path: '/api/v1/holdings/acme/navigation', branch: 'bangkok', department: 'ops'}),
    });
    for (const selection of [{}, {...headers, 'x-erpx-context-revision': '2'}, {...headers, 'x-erpx-workspace-branch': 'forged'}]) {
      const rejected = await markRead(selection);
      expect(rejected.status).toBe(409);
      expect(JSON.parse(rejected.body)).toMatchObject({error: {code: 'WORK_CONTEXT_CHANGED'}});
    }
    const quotationSummary = '/api/v1/holdings/acme/branches/bangkok/departments/ops/commerce/pending-quotations';
    const tileRequest = `/__erpx/apps${quotationSummary}`;
    expect((await get(3104, host, tileRequest)).status).toBe(401);
    expect(await get(3104, host, tileRequest, {Cookie: 'erpx_session=fixture', ...headers})).toEqual({
      status: 200,
      body: JSON.stringify({path:'/api/v1/holdings/acme/commerce/pending-quotations', branch:'bangkok', department:'ops'}),
    });
    const staleTile = await get(3104, host, tileRequest, {Cookie:'erpx_session=fixture', ...headers, 'x-erpx-context-revision':'2'});
    expect(staleTile.status).toBe(409);
    expect(JSON.parse(staleTile.body)).toMatchObject({error:{code:'WORK_CONTEXT_CHANGED'}});
    const routines = '/api/v1/holdings/acme/routine-templates';
    expect((await get(3104, host, routines)).status).toBe(401);
    const denied = await new Promise<{status: number; body: string}>((done, reject) => {
      const req = request({host: '127.0.0.1', port: 3104, path: `${routines}/template-1`,
        headers: {Host: host, Cookie: 'erpx_session=denied', 'x-erpx-context-user': 'spoofed'}}, res => {
        let body = '';
        res.setEncoding('utf8');
        res.on('data', chunk => body += chunk);
        res.once('end', () => done({status: res.statusCode ?? 0, body}));
      });
      req.once('error', reject);
      req.end();
    });
    expect(denied.status).toBe(403);
    expect(JSON.parse(denied.body)).toMatchObject({error: {code: 'FORBIDDEN'}});
    const schedules = '/api/v1/holdings/acme/routine-schedules/schedule-1';
    expect((await get(3104, host, schedules)).status).toBe(401);
    const {holdingNativeCutoverPath, normalizeHoldingNativePath} = await import('../../../scripts/local/native-cutover-routes');
    const policy = '/api/v1/holdings/acme/supplier-bills/policy';
    expect(holdingNativeCutoverPath(policy, 'acme', 'POST')).toBe('supplier-bill-policy');
    for (const method of ['GET', 'HEAD', 'OPTIONS', 'PATCH'])
      expect(holdingNativeCutoverPath(policy, 'acme', method)).toBeUndefined();
    expect(holdingNativeCutoverPath(policy + '/next', 'acme', 'POST')).toBeUndefined();
    for (const action of ['follow', 'reaction']) {
      const path = `/api/v1/holdings/acme/posts/post-1/${action}`;
      expect(holdingNativeCutoverPath(path + '?ignored=1', 'acme', 'PUT')).toBe('social');
      expect(holdingNativeCutoverPath(path + '/more', 'acme', 'PUT')).toBeUndefined();
      expect(holdingNativeCutoverPath(path.replace('post-1', '%2F'), 'acme', 'PUT')).toBeUndefined();
      expect(holdingNativeCutoverPath(path, 'northstar', 'PUT')).toBeUndefined();
      expect(holdingNativeCutoverPath(path, 'acme', 'POST')).toBeUndefined();
    }
    const navigationRead = '/api/v1/holdings/acme/branches/bangkok/navigation';
    for (const path of [navigationRead, `${navigationRead}?include=attention`]) {
      const scoped = normalizeHoldingNativePath(path, 'acme');
      for (const method of ['GET', 'HEAD', 'POST'])
        expect(holdingNativeCutoverPath(scoped.url, 'acme', method)).toBe('navigation-command');
      for (const method of ['PUT', 'PATCH', 'DELETE', 'OPTIONS'])
        expect(holdingNativeCutoverPath(scoped.url, 'acme', method)).toBeUndefined();
    }
    // GET ingress is exact like POST: session and rendered-selection fences
    // apply, and the fixture echo proves the normalized native path crossed.
    const navigationGet = '/api/v1/holdings/acme/branches/bangkok/departments/ops/navigation';
    expect((await get(3104, host, `/__erpx/apps${navigationGet}`)).status).toBe(401);
    expect(await get(3104, host, `/__erpx/apps${navigationGet}?include=attention`, {Cookie: 'erpx_session=fixture', ...headers})).toEqual({
      status: 200,
      body: JSON.stringify({path: '/api/v1/holdings/acme/navigation?include=attention', branch: 'bangkok', department: 'ops'}),
    });
    const staleRead = await get(3104, host, `/__erpx/apps${navigationGet}`, {Cookie: 'erpx_session=fixture', ...headers, 'x-erpx-context-revision': '2'});
    expect(staleRead.status).toBe(409);
    expect(JSON.parse(staleRead.body)).toMatchObject({error: {code: 'WORK_CONTEXT_CHANGED'}});
    expect((await get(3104, host, navigationGet.replace('/acme/', '/northstar/'), {Cookie: 'erpx_session=fixture', ...headers})).status).toBe(404);
    const headRead = await new Promise<{status: number}>((done, reject) => {
      const req = request({host: '127.0.0.1', port: 3104, path: '/__erpx/apps' + navigationGet, method: 'HEAD',
        headers: {Host: host, Cookie: 'erpx_session=fixture', ...headers}}, res => {
        res.resume(); res.once('end', () => done({status: res.statusCode!}));
      });
      req.once('error', reject); req.end();
    });
    expect(headRead.status).toBe(200);
    const editor = '/api/v1/holdings/acme/routine-template-editor-context';
    expect((await get(3104, host, editor)).status).toBe(404);
    expect((await get(3104, host, '/__erpx/apps' + editor)).status).toBe(404);
    expect(holdingNativeCutoverPath(editor + '/unrelated', 'acme', 'GET')).toBeUndefined();
    expect(holdingNativeCutoverPath(routines, 'acme', 'HEAD')).toBe('routine-templates');
    for (const suffix of ['', '/template-1', '/template-1/clone', '/template-1/run', '/template-1/schedules', '/template-1/schedules/schedule-1'])
      expect(holdingNativeCutoverPath(routines + suffix, 'acme', 'POST')).toBe('routine-command');
    expect(holdingNativeCutoverPath(routines + '/template-1/unknown', 'acme', 'POST')).toBe('routine-command');
    expect(holdingNativeCutoverPath(routines + '/template-1/schedules/%2F', 'acme', 'POST')).toBeUndefined();
    expect(holdingNativeCutoverPath(`${routines}/template-1/schedules`, 'acme', 'GET')).toBe('routine-templates');
    const quality = '/api/v1/holdings/acme/quality';
    expect(holdingNativeCutoverPath(quality + '/alert-1/acknowledge', 'acme', 'POST')).toBe('quality-command');
    for (const suffix of ['', '/specifications', '/specifications/spec-1', '/hold-1/cancel', '/hold-1/inspect', '/hold-1/release', '/hold-1/disposition'])
      expect(holdingNativeCutoverPath(quality + suffix, 'acme', 'POST')).toBe('quality-command');
    const encodedSpec = normalizeHoldingNativePath(quality + '/%73pecifications/spec-1?view=draft', 'acme');
    expect(encodedSpec.url).toBe(quality + '/specifications/spec-1?view=draft');
    expect(holdingNativeCutoverPath(encodedSpec.url, 'acme', 'POST')).toBe('quality-command');
    const encodedRelease = normalizeHoldingNativePath(quality + '/hold-1/%72elease', 'acme');
    expect(encodedRelease.url).toBe(quality + '/hold-1/release');
    expect(holdingNativeCutoverPath(encodedRelease.url, 'acme', 'POST')).toBe('quality-command');
    for (const suffix of ['/alert-1/acknowledge/extra', '/%2F/acknowledge', '/specifications/%2F', '/specifications/spec-1/extra'])
      expect(holdingNativeCutoverPath(quality + suffix, 'acme', 'POST')).toBeUndefined();
    for (const suffix of ['', '/hold-1', '/hold-1/cancellations', '/alerts', '/read-plan', '/specifications']) {
      for (const method of ['GET', 'HEAD'])
        expect(holdingNativeCutoverPath(`${quality}${suffix}?view=workspace`, 'acme', method)).toBe('quality-read');
      for (const method of ['DELETE', 'OPTIONS'])
        expect(holdingNativeCutoverPath(quality + suffix, 'acme', method)).toBeUndefined();
    }
    expect(holdingNativeCutoverPath(quality + '/hold-1/detail-core', 'acme', 'GET')).toBe('quality-missing');
    expect(holdingNativeCutoverPath(quality + '/read-plan', 'acme', 'POST')).toBe('quality-missing');
    expect(holdingNativeCutoverPath(quality + '/%2f/cancellations', 'acme', 'GET')).toBeUndefined();
    for (const [method, status, allow] of [['OPTIONS', 204, 'GET, HEAD, OPTIONS, POST'], ['DELETE', 405, undefined]] as const) {
      const response = await new Promise<{status: number; allow?: string}>((resolve, reject) => {
        const req = request({ host: '127.0.0.1', port: 3104, path: '/__erpx/supply' + quality + '/hold-1/cancel', method, headers: { Host: host }, agent: false }, res => {
          res.resume();
          res.once('end', () => resolve({ status: res.statusCode!, allow: res.headers.allow }));
        });
        req.once('error', reject);
        req.end();
      });
      expect(response).toEqual({ status, allow });
    }
    expect((await get(3104, host, quality)).status).toBe(401);
    const scopedQuality = quality.replace('/acme/', '/acme/branches/bangkok/departments/ops/');
    const qualityHeaders = { Cookie: 'erpx_session=fixture', 'x-erpx-workspace-branch': 'forged' };
    const privateQuality = await get(3104, host, `/__erpx/supply${scopedQuality}/hold-1/detail-core`, qualityHeaders);
    expect(privateQuality.status).toBe(404);
    expect(JSON.parse(privateQuality.body)).toMatchObject({error: {code: 'NOT_FOUND'}});
    expect(await get(3104, host, `/__erpx/supply${scopedQuality}`, qualityHeaders)).toEqual({
      status: 200, body: JSON.stringify({ path: quality, branch: 'bangkok', department: 'ops' }),
    });
    const historySuffix = '/hold-1/cancellations?revision=qch1%3Aabcdef';
    expect(await get(3104, host, `/__erpx/supply${scopedQuality}${historySuffix}`, qualityHeaders)).toEqual({
      status: 200, body: JSON.stringify({ path: quality + historySuffix, branch: 'bangkok', department: 'ops' }),
    });
    expect(await get(3104, host, `/__erpx/supply${scopedQuality}${historySuffix.replace('/cancellations', '/%63ancellations')}`, qualityHeaders)).toEqual({
      status: 200, body: JSON.stringify({ path: quality + historySuffix, branch: 'bangkok', department: 'ops' }),
    });
    for (const [method, tail] of [
      ['GET', 'support/record'],
      ['HEAD', 'support/record'],
      ['PATCH', 'support/record'],
      ['DELETE', 'support/record'],
      ['POST', 'support/record/references'],
      ['POST', 'support/record/transition'],
      ['POST', 'support/record/mentions'],
      ['POST', 'support/record/suggestions'],
      ['POST', 'support/record/suggestions/suggestion-1'],
    ] as const)
      expect(holdingNativeCutoverPath(`/api/v1/holdings/acme/records/${tail}`, 'acme', method)).toBe('record-action');
    for (const tail of ['search', 'native-search', '%73earch', 'support%2Frecord', 'support/%2F',
      'support/record/suggestions/%2F', 'support/record/suggestions/suggestion-1/extra',
      'support/record/references/extra', 'support/record/detail'])
      expect(holdingNativeCutoverPath(`/api/v1/holdings/acme/records/${tail}`, 'acme', 'GET')).toBeUndefined();
    await new Promise<void>(done => upstream.close(() => done()));
    const unavailablePreference = await get(3104, host, timePreference);
    expect(unavailablePreference.status).toBe(503);
    expect(JSON.parse(unavailablePreference.body).error.code).toBe('NATIVE_PREFERENCES_UNAVAILABLE');
    const qualityUnavailable = await get(3104, host, quality, qualityHeaders);
    expect(qualityUnavailable.status).toBe(503);
    expect(JSON.parse(qualityUnavailable.body)).toMatchObject({error: {code: 'NATIVE_QUALITY_UNAVAILABLE'}});
    const suggestions = '/api/v1/holdings/acme/records/support/record/suggestions';
    for (const [app, path, code] of [
      ['apps', `${schedules}/pause`, 'NATIVE_ROUTINES_UNAVAILABLE'],
      ['apps', suggestions, 'NATIVE_RECORD_REGISTRY_UNAVAILABLE'],
      ['apps', `${suggestions}/suggestion-1`, 'NATIVE_RECORD_REGISTRY_UNAVAILABLE'],
      ['supply', `${quality}/alert-1/acknowledge`, 'NATIVE_QUALITY_UNAVAILABLE'],
      ['supply', quality, 'NATIVE_QUALITY_UNAVAILABLE'],
      ['supply', `${quality}/hold-1/cancel`, 'NATIVE_QUALITY_UNAVAILABLE'],
      ['supply', `${quality}/hold-1/inspect`, 'NATIVE_QUALITY_UNAVAILABLE'],
      ['supply', `${quality}/hold-1/release`, 'NATIVE_QUALITY_UNAVAILABLE'],
      ['supply', `${quality}/hold-1/disposition`, 'NATIVE_QUALITY_UNAVAILABLE'],
    ] as const) {
      const unavailable = await new Promise<{status: number; body: string}>((done, reject) => {
        const req = request({host: '127.0.0.1', port: 3104, path: `/__erpx/${app}${path}`,
          method: 'POST', headers: {Host: host, Cookie: 'erpx_session=fixture'}}, res => {
          let body = '';
          res.setEncoding('utf8');
          res.on('data', chunk => body += chunk);
          res.once('end', () => done({status: res.statusCode ?? 0, body}));
        });
        req.once('error', reject);
        req.end();
      });
      expect(unavailable.status).toBe(503);
      expect(JSON.parse(unavailable.body)).toMatchObject({error: {code}});
    }
  } finally {
    await gateway?.close();
    await new Promise<void>(done => upstream.close(() => done()));
    await rm(root, { recursive: true, force: true });
  }
});

it('prewarms only exact contributor authorities and declared app health paths',async()=>{
  await free(3104);const seen:{host:string|undefined;path:string|undefined}[]=[];
  const server=createServer((req,res)=>{seen.push({host:req.headers.host,path:req.url});res.setHeader('X-ERPX-App','finance');res.end('ready');});
  await new Promise<void>(done=>server.listen(3104,'127.0.0.1',done));
  try{
    const profile={profile:'container-localhost',nodeEnv:'development' as const,path:'/__erpx/finance/api/health'};
    for(const host of ['account.erpx.localhost:3443','acme.erpx.localhost:3443','northstar.erpx.localhost:3443','erpx-internal.erpx.localhost:3443'])expect((await prewarmHost(host,'finance',profile)).code).toBe(0);
    expect(seen).toHaveLength(4);expect(seen.every(row=>row.path===profile.path)).toBe(true);
    for(const host of ['acme.erpx.localhost','acme.erpx.localhost:443','evil.erpx.localhost:3443','acme.erpx.localhost:3443.evil.invalid','acme.jesadakorn.com'])expect((await prewarmHost(host,'finance',profile)).stderr).toContain('EXPLICIT_GATEWAY_PREWARM_REQUIRED');
    expect((await prewarmHost('acme.erpx.localhost:3443','finance',{...profile,nodeEnv:'production'})).stderr).toContain('EXPLICIT_GATEWAY_PREWARM_REQUIRED');
    expect((await prewarmHost('acme.erpx.localhost:3443','finance',{...profile,path:'/__erpx/apps/api/health'})).stderr).toContain('INVALID_PREWARM_PATH');
    expect(seen).toHaveLength(4);
  }finally{await new Promise<void>((done,reject)=>server.close(error=>error?reject(error):done()));}
});

it('cuts over only the exact Holding Company selection POST', async () => {
  const { holdingNativeCutoverPath, isHoldingCompanySelectionPath, respondToPostOnlyMethod } =
    await import('../../../scripts/local/native-cutover-routes');
  const path = '/api/v1/holdings/acme/companies/active';
  expect(holdingNativeCutoverPath(path, 'acme', 'POST')).toBe('company-selection');
  expect(holdingNativeCutoverPath(path, 'northstar', 'POST')).toBeUndefined();
  expect(holdingNativeCutoverPath(path + '/other', 'acme', 'POST')).toBeUndefined();
  expect(holdingNativeCutoverPath(path, 'acme', 'GET')).toBeUndefined();
  expect(isHoldingCompanySelectionPath(path, 'acme')).toBe(true);
  const seen: Array<[number, string]> = [];
  const response = {
    writeHead: (status: number, headers: { Allow: string }) => seen.push([status, headers.Allow]),
    end: () => {},
  } as unknown as import('node:http').ServerResponse;
  expect(respondToPostOnlyMethod(response, 'POST')).toBe(false);
  expect(respondToPostOnlyMethod(response, 'OPTIONS')).toBe(true);
  expect(respondToPostOnlyMethod(response, 'GET')).toBe(true);
  expect(seen).toEqual([[204, 'POST, OPTIONS'], [405, 'POST, OPTIONS']]);
  const assignments = '/api/v1/holdings/acme/assignments/active';
  for (const method of ['GET', 'HEAD', 'POST']) {
    expect(holdingNativeCutoverPath(assignments, 'acme', method)).toBe('assignment-selection');
  }
  expect(holdingNativeCutoverPath(assignments, 'northstar', 'POST')).toBeUndefined();
  expect(holdingNativeCutoverPath(assignments, 'acme', 'PATCH')).toBeUndefined();
  const requestPreview = '/api/v1/holdings/acme/requests/preview';
  expect(holdingNativeCutoverPath(requestPreview, 'acme', 'POST')).toBe('request-preview');
  expect(holdingNativeCutoverPath(requestPreview, 'acme', 'GET')).toBeUndefined();
  expect(holdingNativeCutoverPath(requestPreview, 'acme', 'OPTIONS')).toBeUndefined();
  expect(holdingNativeCutoverPath(requestPreview, 'northstar', 'POST')).toBeUndefined();
  expect(holdingNativeCutoverPath(requestPreview + '/other', 'acme', 'POST')).toBeUndefined();
});
it('dispatches holding-host platform sign-out to the native API and keeps account-host sign-out on the account transport', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-signout-dispatch-')));
  const calls: Array<{ host?: string; transport?: string; url?: string }> = [];
  const owner = createServer((req, res) => {
    calls.push({ host: req.headers.host, transport: req.headers['x-erpx-api-transport'] as string | undefined, url: req.url });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3295]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|POST|/api/auth/sign-out' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string, origin: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: origin, Cookie: 'session=synthetic', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const holding = await send('acme.jesadakorn.com', '/api/auth/sign-out', 'POST', 'https://acme.jesadakorn.com');
    expect(holding.status).toBe(200);
    expect(calls).toEqual([{ host: 'acme.jesadakorn.com', transport: 'public', url: '/api/auth/sign-out' }]);
    const account = await send('account-dev-erpx.jesadakorn.com', '/api/auth/sign-out', 'POST', 'https://account-dev-erpx.jesadakorn.com');
    expect(account.status).toBe(200);
    expect(calls[1]).toEqual({ host: 'account-dev-erpx.jesadakorn.com', transport: undefined, url: '/api/auth/sign-out' });
    expect((await send('northstar.jesadakorn.com', '/api/auth/sign-out', 'POST', 'https://northstar.jesadakorn.com')).status).toBe(404);
    expect((await send('acme.jesadakorn.com', '/api/auth/sign-in/email', 'POST', 'https://acme.jesadakorn.com')).status).toBe(404);
    expect((await send('acme.jesadakorn.com', '/api/auth/sign-out', 'OPTIONS', 'https://acme.jesadakorn.com')).status).toBe(404);
    expect(calls).toHaveLength(2);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('dispatches registered price-list-workspace reads past the native-private-read intercept and keeps sibling private reads blocked', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-pricelist-dispatch-')));
  const calls: Array<{ host?: string; method?: string; transport?: string; url?: string }> = [];
  const owner = createServer((req, res) => {
    if (!req.url?.startsWith('/internal/session-context'))
      calls.push({ host: req.headers.host, method: req.method, transport: req.headers['x-erpx-api-transport'] as string | undefined, url: req.url });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true, data: { companyId: 'acme-co', userId: 'native-user', modules: ['sales.read'] } }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3295]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/sales/price-list-workspace,acme.jesadakorn.com|GET|/api/v1/holdings/acme/projects/{id}/handoffs,acme.jesadakorn.com|GET|/api/v1/holdings/acme/talent/requisitions,acme.jesadakorn.com|GET|/api/v1/holdings/acme/talent/requisitions/{id},acme.jesadakorn.com|POST|/api/v1/holdings/acme/sales/orders/{id}/cancel' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string, origin: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: origin, Cookie: 'session=synthetic', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
    const priceList = '/api/v1/holdings/acme/sales/price-list-workspace';
    expect((await send(acme, priceList, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, priceList + '?x=1', 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/projects/project-1/handoffs', 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/talent/requisitions', 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/talent/requisitions/req-1', 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/sales/orders/order-1/cancel', 'POST', `https://${acme}`)).status).toBe(200);
    expect(calls).toEqual([
      { host: acme, method: 'GET', transport: 'public', url: priceList },
      { host: acme, method: 'GET', transport: 'public', url: priceList + '?x=1' },
      { host: acme, method: 'GET', transport: 'public', url: '/api/v1/holdings/acme/projects/project-1/handoffs' },
      { host: acme, method: 'GET', transport: 'public', url: '/api/v1/holdings/acme/talent/requisitions' },
      { host: acme, method: 'GET', transport: 'public', url: '/api/v1/holdings/acme/talent/requisitions/req-1' },
      { host: acme, method: 'POST', transport: 'public', url: '/api/v1/holdings/acme/sales/orders/order-1/cancel' },
    ]);
    expect((await send(acme, priceList, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(acme, priceList, 'OPTIONS', `https://${acme}`)).status).toBe(404);
    expect((await send(northstar, '/api/v1/holdings/northstar/sales/price-list-workspace', 'GET', `https://${northstar}`)).status).toBe(404);
    expect((await send(acme, '/api/v1/holdings/acme/people-payroll/leave-policy-history', 'GET', `https://${acme}`)).status).toBe(404);
    expect(calls).toHaveLength(6);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('dispatches registered manufacturing specs, planning workspace, and production order reads to the native owner', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-manufacturing-dispatch-')));
  const calls: Array<{ host?: string; method?: string; transport?: string; url?: string }> = [];
  const owner = createServer((req, res) => {
    if (!req.url?.startsWith('/internal/session-context'))
      calls.push({ host: req.headers.host, method: req.method, transport: req.headers['x-erpx-api-transport'] as string | undefined, url: req.url });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true, data: { companyId: 'acme-co', userId: 'native-user', modules: ['manufacturing.read'] } }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3296]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/manufacturing/specifications,acme.jesadakorn.com|GET|/api/v1/holdings/acme/planning/workspace,acme.jesadakorn.com|GET|/api/v1/holdings/acme/production/orders,acme.jesadakorn.com|GET|/api/v1/holdings/acme/production/orders/{id},acme.jesadakorn.com|GET|/api/v1/holdings/acme/production/orders/{id}/events' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string, origin: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: origin, Cookie: 'session=synthetic', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
    const specs = '/api/v1/holdings/acme/manufacturing/specifications';
    expect((await send(acme, specs, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, specs + '?specification=spec-1', 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/planning/workspace', 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/production/orders', 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/production/orders/order-1', 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/production/orders/order-1/events', 'GET', `https://${acme}`)).status).toBe(200);
    expect(calls).toEqual([
      { host: acme, method: 'GET', transport: 'public', url: specs },
      { host: acme, method: 'GET', transport: 'public', url: specs + '?specification=spec-1' },
      { host: acme, method: 'GET', transport: 'public', url: '/api/v1/holdings/acme/planning/workspace' },
      { host: acme, method: 'GET', transport: 'public', url: '/api/v1/holdings/acme/production/orders' },
      { host: acme, method: 'GET', transport: 'public', url: '/api/v1/holdings/acme/production/orders/order-1' },
      { host: acme, method: 'GET', transport: 'public', url: '/api/v1/holdings/acme/production/orders/order-1/events' },
    ]);
    expect((await send(acme, specs, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(northstar, '/api/v1/holdings/northstar/manufacturing/specifications', 'GET', `https://${northstar}`)).status).toBe(404);
    expect(calls).toHaveLength(6);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('dispatches registered assets reads and downtime evidence past the direct-resource intercept', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-assets-dispatch-')));
  const calls: Array<{ host?: string; method?: string; transport?: string; url?: string }> = [];
  const owner = createServer((req, res) => {
    if (!req.url?.startsWith('/internal/session-context'))
      calls.push({ host: req.headers.host, method: req.method, transport: req.headers['x-erpx-api-transport'] as string | undefined, url: req.url });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true, data: { companyId: 'acme-co', userId: 'native-user', modules: ['assets.read'] } }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3296]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/assets,acme.jesadakorn.com|POST|/api/v1/holdings/acme/assets,acme.jesadakorn.com|GET|/api/v1/holdings/acme/maintenance/downtime-evidence' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string, origin: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: origin, Cookie: 'session=synthetic', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com', account = 'account-dev-erpx.jesadakorn.com';
    const list = '/api/v1/holdings/acme/assets';
    const downtime = '/api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to=1&query=x&limit=1';
    expect((await send(acme, list, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, list + '?id=asset-1', 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, downtime, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, list, 'POST', `https://${acme}`)).status).toBe(200);
    expect(calls).toEqual([
      { host: acme, method: 'GET', transport: 'public', url: list },
      { host: acme, method: 'GET', transport: 'public', url: list + '?id=asset-1' },
      { host: acme, method: 'GET', transport: 'public', url: downtime },
      { host: acme, method: 'POST', transport: 'public', url: list },
    ]);
    expect((await send(acme, '/api/v1/holdings/acme/maintenance/downtime-evidence', 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(northstar, '/api/v1/holdings/northstar/assets', 'GET', `https://${northstar}`)).status).toBe(405);
    expect((await send(account, list, 'GET', `https://${account}`)).status).toBe(404);
    expect(calls).toHaveLength(4);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('dispatches compiled price-list, assets, sign-out, forecast, marketing and inventory legs to the native owner', async () => {
  await free(3104); await free(3299);
  const { startCompiledWorkspaceGateway } = await import('../../../scripts/local/compiled-workspace-gateway');
  const calls: Array<{ method?: string; url?: string; host?: string; transport?: string; user?: string; company?: string; assignment?: string; cookie?: string; platformAssignment?: string; publicIp?: string; body: string }> = [];
  let sessionCalls = 0;
  const owner = createServer((req, res) => {
    if (req.url?.startsWith('/internal/session-context')) {
      sessionCalls++;
      req.resume();
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ status: true, data: { companyId: 'acme-co', userId: 'native-user', assignmentId: 'assignment-1', revision: 1, assignmentVersion: 2, modules: ['sales.read'] } }));
      return;
    }
    const chunks: Buffer[] = [];
    req.on('data', (chunk: Buffer) => chunks.push(chunk));
    req.once('end', () => {
      calls.push({ method: req.method, url: req.url, host: req.headers.host, transport: req.headers['x-erpx-api-transport'] as string | undefined, user: req.headers['x-erpx-context-user'] as string | undefined, company: req.headers['x-erpx-context-company'] as string | undefined, assignment: req.headers['x-erpx-context-assignment'] as string | undefined, cookie: req.headers.cookie, platformAssignment: req.headers['x-erpx-platform-assignment'] as string | undefined, publicIp: req.headers['x-erpx-public-ip'] as string | undefined, body: Buffer.concat(chunks).toString('utf8') });
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ status: true, data: { ok: true } }));
    });
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(3299, '127.0.0.1', resolve); });
  const base = compiledRouting();
  let gateway: Awaited<ReturnType<typeof startCompiledWorkspaceGateway>> | undefined;
  try {
    gateway = await startCompiledWorkspaceGateway({ ...base, hosts: { ...base.hosts, 'acme.jesadakorn.com': 'sales', 'northstar.jesadakorn.com': 'sales' }, api: 3299 }, 3104);
    const send = (host: string, path: string, method: string, headers: Record<string, string> = {}, body?: string) => new Promise<{ status: number; body: string; allow?: string }>((resolve, reject) => {
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, ...headers } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text, allow: res.headers.allow }));
      });
      req.once('error', reject);
      req.end(body);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com', account = 'account.fixture.invalid', admin = 'admin.fixture.invalid', forms = 'forms.fixture.invalid';
    const cookie = { Cookie: 'session=synthetic' };
    const selection = { 'x-erpx-context-company': 'browser-co', 'x-erpx-context-assignment': 'assignment-1', 'x-erpx-context-revision': '1', 'x-erpx-context-assignment-version': '2' };
    const priceList = '/api/v1/holdings/acme/sales/price-list-workspace';
    const northstarPriceList = '/api/v1/holdings/northstar/sales/price-list-workspace';
    const assets = '/api/v1/holdings/acme/assets';
    expect((await send(acme, priceList, 'GET', cookie)).status).toBe(200);
    expect((await send(acme, priceList + '?x=1', 'GET', cookie)).status).toBe(200);
    expect((await send(northstar, northstarPriceList, 'GET', cookie)).status).toBe(200);
    expect((await send(acme, assets, 'GET', { ...cookie, ...selection })).status).toBe(200);
    expect((await send(acme, assets + '?id=asset-1', 'GET', { ...cookie, ...selection })).status).toBe(200);
    expect((await send(acme, '/api/auth/sign-out', 'POST', { ...cookie, Origin: `https://${acme}` }, '{}')).status).toBe(200);
    expect((await send(account, '/api/auth/sign-out', 'POST', { ...cookie, Origin: `https://${account}` }, '{}')).status).toBe(200);
    expect((await send(admin, '/api/v1/platform/billing/forecast', 'GET', { ...cookie, 'x-erpx-platform-assignment': 'platform-1' })).status).toBe(200);
    expect((await send(forms, '/api/public/marketing/acme/form-1', 'GET', cookie)).status).toBe(200);
    expect((await send(forms, '/api/public/marketing/acme/form-1', 'POST', { Origin: `https://${forms}`, 'Content-Type': 'application/json', 'Idempotency-Key': 'form-submit-001' }, '{"name":"Fixture"}')).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/inventory/availability', 'GET', { ...cookie, ...selection })).status).toBe(200);
    const sessionsBeforeTransfer = sessionCalls;
    expect((await send(acme, '/api/v1/holdings/acme/inventory/native-transfer-list/read', 'POST', { ...cookie, ...selection, 'Content-Type': 'application/json' }, '{}')).status).toBe(200);
    expect(sessionCalls).toBe(sessionsBeforeTransfer);
    expect((await send(acme, '/api/v1/holdings/acme/projects/project-1/handoffs', 'GET', cookie)).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/talent/requisitions', 'POST', { ...cookie, 'Content-Type': 'application/json' }, '{}')).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/projects/project-1/cost-sources', 'GET', cookie)).status).toBe(200);
    expect(calls.map(({ method, url, host }) => ({ method, url, host }))).toEqual([
      { method: 'GET', url: priceList, host: acme },
      { method: 'GET', url: priceList + '?x=1', host: acme },
      { method: 'GET', url: northstarPriceList, host: northstar },
      { method: 'GET', url: assets, host: acme },
      { method: 'GET', url: assets + '?id=asset-1', host: acme },
      { method: 'POST', url: '/api/auth/sign-out', host: acme },
      { method: 'POST', url: '/api/auth/sign-out', host: account },
      { method: 'GET', url: '/api/v1/platform/billing/forecast', host: admin },
      { method: 'GET', url: '/api/v1/holdings/acme/marketing/public-forms/form-1/presentation', host: acme },
      { method: 'POST', url: '/api/v1/holdings/acme/marketing/public-forms/form-1/submissions', host: acme },
      { method: 'GET', url: '/api/v1/holdings/acme/inventory/availability', host: acme },
      { method: 'POST', url: '/api/v1/holdings/acme/inventory/native-transfer-list/read', host: acme },
      { method: 'GET', url: '/api/v1/holdings/acme/projects/project-1/handoffs', host: acme },
      { method: 'POST', url: '/api/v1/holdings/acme/talent/requisitions', host: acme },
      { method: 'GET', url: '/api/v1/holdings/acme/projects/project-1/cost-sources', host: acme },
    ]);
    expect(calls[0]).toMatchObject({ transport: 'public', user: 'native-user', company: 'acme-co' });
    expect(calls[3]).toMatchObject({ transport: 'public', user: 'native-user', company: 'acme-co' });
    expect(calls[5]).toMatchObject({ transport: 'public', user: undefined });
    expect(calls[6]).toMatchObject({ transport: undefined });
    expect(calls[7]).toMatchObject({ platformAssignment: 'platform-1' });
    expect(calls[8]).toMatchObject({ transport: 'public', cookie: undefined });
    expect(calls[9]).toMatchObject({ transport: 'public', publicIp: 'local' });
    expect(JSON.parse(calls[9]!.body)).toEqual({ name: 'Fixture', versioned: true });
    expect(calls[10]).toMatchObject({ user: 'native-user', company: 'acme-co', assignment: 'assignment-1' });
    expect(calls[11]).toMatchObject({ user: undefined, company: 'browser-co', assignment: 'assignment-1' });
    expect(sessionCalls).toBe(9);
    expect((await send(acme, priceList, 'POST', { ...cookie, 'Content-Type': 'application/json' }, '{}')).status).toBe(404);
    expect((await send(acme, priceList, 'OPTIONS', cookie)).status).toBe(404);
    expect((await send(acme, northstarPriceList, 'GET', cookie)).status).toBe(404);
    expect((await send(acme, '/api/v1/holdings/acme/people-payroll/leave-policy-history', 'GET', cookie)).status).toBe(404);
    expect((await send(acme, '/api/v1/holdings/acme/routine-template-editor-context', 'GET', cookie)).status).toBe(404);
    expect((await send(acme, assets, 'HEAD', { ...cookie, ...selection })).status).toBe(405);
    expect(await send(acme, assets, 'OPTIONS', cookie)).toMatchObject({ status: 204, allow: 'OPTIONS, POST' });
    expect((await send(account, assets, 'GET', cookie)).status).toBe(404);
    expect((await send(acme, '/api/auth/sign-in/email', 'POST', { ...cookie, Origin: `https://${acme}` }, '{}')).status).toBe(404);
    expect((await send(acme, '/api/v1/platform/billing/forecast', 'GET', cookie)).status).toBe(404);
    expect((await send(forms, '/api/public/marketing/acme/form-1?x=1', 'POST', { Origin: `https://${forms}`, 'Content-Type': 'application/json', 'Idempotency-Key': 'form-submit-001' }, '{}')).status).toBe(422);
    expect(calls).toHaveLength(15);
    expect(sessionCalls).toBe(9);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
  }
}, 15_000);
it('dispatches registered pos front-workspace reads to the native owner', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-pos-front-dispatch-')));
  const calls: Array<{ host?: string; method?: string; transport?: string; url?: string }> = [];
  const owner = createServer((req, res) => {
    if (!req.url?.startsWith('/internal/session-context'))
      calls.push({ host: req.headers.host, method: req.method, transport: req.headers['x-erpx-api-transport'] as string | undefined, url: req.url });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true, data: { companyId: 'acme-co', userId: 'native-user', registers: [] } }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3296]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/pos/front-workspace' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string, origin: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: origin, Cookie: 'session=synthetic', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
    const front = '/api/v1/holdings/acme/pos/front-workspace';
    expect((await send(acme, front, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, front + '?tab=kitchen', 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, front + '?sale=sale-1', 'GET', `https://${acme}`)).status).toBe(200);
    expect(calls).toEqual([
      { host: acme, method: 'GET', transport: 'public', url: front },
      { host: acme, method: 'GET', transport: 'public', url: front + '?tab=kitchen' },
      { host: acme, method: 'GET', transport: 'public', url: front + '?sale=sale-1' },
    ]);
    expect((await send(acme, front, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(northstar, '/api/v1/holdings/northstar/pos/front-workspace', 'GET', `https://${northstar}`)).status).toBe(404);
    expect(calls).toHaveLength(3);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('dispatches registered talent workspace, hire-handoffs, and project members reads to the native owner', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-talent-projects-dispatch-')));
  const calls: Array<{ host?: string; method?: string; transport?: string; url?: string }> = [];
  const owner = createServer((req, res) => {
    if (!req.url?.startsWith('/internal/session-context'))
      calls.push({ host: req.headers.host, method: req.method, transport: req.headers['x-erpx-api-transport'] as string | undefined, url: req.url });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true, data: { companyId: 'acme-co', userId: 'native-user' } }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3296]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/talent/workspace,acme.jesadakorn.com|GET|/api/v1/holdings/acme/talent/hire-handoffs,acme.jesadakorn.com|GET|/api/v1/holdings/acme/projects/{id}/members' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string, origin: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: origin, Cookie: 'session=synthetic', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
    const workspace = '/api/v1/holdings/acme/talent/workspace';
    const hireHandoffs = '/api/v1/holdings/acme/talent/hire-handoffs';
    const members = '/api/v1/holdings/acme/projects/project-1/members';
    expect((await send(acme, workspace, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, hireHandoffs, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, members, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, members + '?view=all', 'GET', `https://${acme}`)).status).toBe(200);
    expect(calls).toEqual([
      { host: acme, method: 'GET', transport: 'public', url: workspace },
      { host: acme, method: 'GET', transport: 'public', url: hireHandoffs },
      { host: acme, method: 'GET', transport: 'public', url: members },
      { host: acme, method: 'GET', transport: 'public', url: members + '?view=all' },
    ]);
    expect((await send(acme, workspace, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(acme, members, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(northstar, '/api/v1/holdings/northstar/talent/workspace', 'GET', `https://${northstar}`)).status).toBe(404);
    expect((await send(northstar, '/api/v1/holdings/northstar/projects/project-1/members', 'GET', `https://${northstar}`)).status).toBe(404);
    expect(calls).toHaveLength(4);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('dispatches registered projects write and cost reads to the native owner', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-projects-dispatch-')));
  const calls: Array<{ host?: string; method?: string; transport?: string; url?: string }> = [];
  const owner = createServer((req, res) => {
    if (!req.url?.startsWith('/internal/session-context'))
      calls.push({ host: req.headers.host, method: req.method, transport: req.headers['x-erpx-api-transport'] as string | undefined, url: req.url });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true, data: { companyId: 'acme-co', userId: 'native-user' } }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3296]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|POST|/api/v1/holdings/acme/projects,acme.jesadakorn.com|POST|/api/v1/holdings/acme/projects/{id},acme.jesadakorn.com|POST|/api/v1/holdings/acme/projects/{id}/milestones,acme.jesadakorn.com|GET|/api/v1/holdings/acme/projects/{id}/cost-allocations,acme.jesadakorn.com|GET|/api/v1/holdings/acme/projects/{id}/cost-sources' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string, origin: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: origin, Cookie: 'session=synthetic', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
    const create = '/api/v1/holdings/acme/projects';
    const edit = '/api/v1/holdings/acme/projects/project-1';
    const milestone = '/api/v1/holdings/acme/projects/project-1/milestones';
    const allocations = '/api/v1/holdings/acme/projects/project-1/cost-allocations';
    const sources = '/api/v1/holdings/acme/projects/project-1/cost-sources';
    expect((await send(acme, create, 'POST', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, edit, 'POST', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, milestone, 'POST', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, allocations, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, allocations + '?view=all', 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, sources, 'GET', `https://${acme}`)).status).toBe(200);
    expect(calls).toEqual([
      { host: acme, method: 'POST', transport: 'public', url: create },
      { host: acme, method: 'POST', transport: 'public', url: edit },
      { host: acme, method: 'POST', transport: 'public', url: milestone },
      { host: acme, method: 'GET', transport: 'public', url: allocations },
      { host: acme, method: 'GET', transport: 'public', url: allocations + '?view=all' },
      { host: acme, method: 'GET', transport: 'public', url: sources },
    ]);
    expect((await send(acme, allocations, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(acme, sources, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(acme, milestone + '/m1/transition', 'GET', `https://${acme}`)).status).toBe(404);
    expect((await send(northstar, '/api/v1/holdings/northstar/projects', 'POST', `https://${northstar}`)).status).toBe(404);
    expect((await send(northstar, '/api/v1/holdings/northstar/projects/project-1/cost-sources', 'GET', `https://${northstar}`)).status).toBe(404);
    expect(calls).toHaveLength(6);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('dispatches registered workflow approvals reads to the native owner', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-workflow-approvals-dispatch-')));
  const calls: Array<{ host?: string; method?: string; transport?: string; url?: string }> = [];
  const owner = createServer((req, res) => {
    if (!req.url?.startsWith('/internal/session-context'))
      calls.push({ host: req.headers.host, method: req.method, transport: req.headers['x-erpx-api-transport'] as string | undefined, url: req.url });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true, data: { companyId: 'acme-co', userId: 'native-user', approvals: [], evaluatedAt: 1 } }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3296]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/workflow/approvals,acme.jesadakorn.com|GET|/api/v1/holdings/acme/workflow/approvals/{kind}/{record_id}/evidence' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string, origin: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: origin, Cookie: 'session=synthetic', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
    const list = '/api/v1/holdings/acme/workflow/approvals';
    const evidence = '/api/v1/holdings/acme/workflow/approvals/expense/expense-1/evidence';
    expect((await send(acme, list, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, evidence, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, list + '?view=all', 'GET', `https://${acme}`)).status).toBe(200);
    expect(calls).toEqual([
      { host: acme, method: 'GET', transport: 'public', url: list },
      { host: acme, method: 'GET', transport: 'public', url: evidence },
      { host: acme, method: 'GET', transport: 'public', url: list + '?view=all' },
    ]);
    expect((await send(acme, list, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(acme, evidence, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(northstar, '/api/v1/holdings/northstar/workflow/approvals', 'GET', `https://${northstar}`)).status).toBe(404);
    expect(calls).toHaveLength(3);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('forwards supply procurement with server stamps, bills without injected context user, and transit with session-derived user and modules while leave and supplier-bill policy still receive it', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-supply-injection-dispatch-')));
  const calls: Array<{ assignment?: string; company?: string; method?: string; modules?: string; permissions?: string; revision?: string; transport?: string; url?: string; user?: string }> = [];
  let contextCalls = 0;
  let workRolesCalls = 0;
  const owner = createServer((req, res) => {
    if (req.url?.startsWith('/internal/session-context')) {
      contextCalls++;
      req.resume();
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ data: { companyId: 'acme-co', holdingId: 'acme', userId: 'native-user', assignmentId: 'assignment-1', revision: 1, assignmentVersion: 2, role: 'holding_owner', assignmentScopeKind: 'holding', modules: ['procurement', 'supply'] } }));
      return;
    }
    if (req.url?.startsWith('/api/v1/holdings/acme/field-service/work-roles/context')) {
      workRolesCalls++;
      req.resume();
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ data: { valid: true, userId: 'native-user', companyId: 'acme-co', branchId: null, departmentId: null, expiresAt: 1798301935306, selection: { assignmentId: 'assignment-1', assignmentVersion: 2, revision: 1, expiresAt: 1798301935306 }, context: { expiresAt: 1798301935306, modules: ['procurement', 'supply'], iam: { permissions: ['commerce.read', 'commerce.purchase'] } } } }));
      return;
    }
    calls.push({ method: req.method, url: req.url, company: req.headers['x-erpx-context-company'] as string | undefined, assignment: req.headers['x-erpx-context-assignment'] as string | undefined, revision: req.headers['x-erpx-context-revision'] as string | undefined, user: req.headers['x-erpx-context-user'] as string | undefined, modules: req.headers['x-erpx-context-modules'] as string | undefined, permissions: req.headers['x-erpx-context-permissions'] as string | undefined, transport: req.headers['x-erpx-api-transport'] as string | undefined });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true, data: {} }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3297]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/procurement-rfqs,acme.jesadakorn.com|POST|/api/v1/holdings/acme/procurement-rfqs,acme.jesadakorn.com|GET|/api/v1/holdings/acme/procurement-rfqs/{id},acme.jesadakorn.com|POST|/api/v1/holdings/acme/procurement-rfqs/{id},acme.jesadakorn.com|GET|/api/v1/holdings/acme/supplier-bills,acme.jesadakorn.com|POST|/api/v1/holdings/acme/supplier-bills,acme.jesadakorn.com|GET|/api/v1/holdings/acme/supplier-bills/{id},acme.jesadakorn.com|POST|/api/v1/holdings/acme/supplier-bills/{id},acme.jesadakorn.com|GET|/api/v1/holdings/acme/supplier-bills/policy,acme.jesadakorn.com|POST|/api/v1/holdings/acme/supplier-bills/policy,acme.jesadakorn.com|GET|/api/v1/holdings/acme/stock-transit,acme.jesadakorn.com|GET|/api/v1/holdings/acme/stock-transit/{id},acme.jesadakorn.com|POST|/api/v1/holdings/acme/stock-transit/{id}/{action},acme.jesadakorn.com|GET|/api/v1/holdings/acme/leave/summary' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string, extra: Record<string, string> = {}) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: `https://${host}`, Cookie: 'session=synthetic', 'x-erpx-context-company': 'acme-co', 'x-erpx-context-assignment': 'assignment-1', 'x-erpx-context-revision': '1', 'x-erpx-context-assignment-version': '2', ...extra, ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
    const rfqs = '/api/v1/holdings/acme/procurement-rfqs';
    const bills = '/api/v1/holdings/acme/supplier-bills';
    const transit = '/api/v1/holdings/acme/stock-transit';
    expect((await send(acme, rfqs, 'GET')).status).toBe(200);
    expect((await send(acme, rfqs + '/bogus-557', 'GET')).status).toBe(200);
    expect((await send(acme, rfqs, 'POST')).status).toBe(200);
    expect((await send(acme, bills, 'GET')).status).toBe(200);
    expect((await send(acme, bills, 'POST')).status).toBe(200);
    expect((await send(acme, rfqs, 'GET', { 'x-erpx-context-user': 'stale-user' })).status).toBe(200);
    expect((await send(acme, bills, 'GET', { 'x-erpx-context-user': 'stale-user' })).status).toBe(200);
    expect((await send(acme, transit, 'GET')).status).toBe(200);
    expect((await send(acme, transit + '/bogus-557', 'GET')).status).toBe(200);
    expect((await send(acme, transit + '/transit-1/dispatch', 'POST', { 'Idempotency-Key': 'transit-dispatch-557' })).status).toBe(200);
    expect(contextCalls).toBe(7);
    expect(workRolesCalls).toBe(4);
    expect(calls).toEqual([
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', permissions: 'commerce.read,commerce.purchase', revision: '1', transport: 'public', url: rfqs, user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', permissions: 'commerce.read,commerce.purchase', revision: '1', transport: 'public', url: rfqs + '/bogus-557', user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'POST', modules: 'procurement,supply', permissions: 'commerce.read,commerce.purchase', revision: '1', transport: 'public', url: rfqs, user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: undefined, permissions: undefined, revision: '1', transport: 'public', url: bills, user: undefined },
      { assignment: 'assignment-1', company: 'acme-co', method: 'POST', modules: undefined, permissions: undefined, revision: '1', transport: 'public', url: bills, user: undefined },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', permissions: 'commerce.read,commerce.purchase', revision: '1', transport: 'public', url: rfqs, user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: undefined, permissions: undefined, revision: '1', transport: 'public', url: bills, user: undefined },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', permissions: undefined, revision: '1', transport: 'public', url: transit, user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', permissions: undefined, revision: '1', transport: 'public', url: transit + '/bogus-557', user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'POST', modules: 'procurement,supply', permissions: undefined, revision: '1', transport: 'public', url: transit + '/transit-1/dispatch', user: 'native-user' },
    ]);
    const leave = '/api/v1/holdings/acme/leave/summary';
    const policy = bills + '/policy';
    expect((await send(acme, leave, 'GET')).status).toBe(200);
    expect((await send(acme, policy, 'GET')).status).toBe(200);
    expect((await send(acme, policy, 'POST', { 'Idempotency-Key': 'supplier-policy-557' })).status).toBe(200);
    expect((await send(acme, bills + '/bogus-557', 'GET')).status).toBe(200);
    expect(calls.slice(10)).toEqual([
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', revision: '1', transport: 'public', url: leave, user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', revision: '1', transport: 'public', url: policy, user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'POST', modules: 'procurement,supply', revision: '1', transport: 'public', url: policy, user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', revision: '1', transport: 'public', url: bills + '/bogus-557', user: 'native-user' },
    ]);
    expect(contextCalls).toBe(11);
    expect(workRolesCalls).toBe(4);
    expect((await send(northstar, rfqs, 'GET')).status).toBe(404);
    expect(calls).toHaveLength(14);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('dispatches registered support evidence, sla policy, and event history reads to the native owner', async () => {
  await free(3104);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-support-subpaths-dispatch-')));
  const calls: Array<{ host?: string; method?: string; transport?: string; url?: string }> = [];
  const owner = createServer((req, res) => {
    if (!req.url?.startsWith('/internal/session-context'))
      calls.push({ host: req.headers.host, method: req.method, transport: req.headers['x-erpx-api-transport'] as string | undefined, url: req.url });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true, data: { companyId: 'acme-co', userId: 'native-user' } }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3296]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/support/evidence,acme.jesadakorn.com|GET|/api/v1/holdings/acme/support/sla/policies/work,acme.jesadakorn.com|GET|/api/v1/holdings/acme/support/sla/policies/{id},acme.jesadakorn.com|GET|/api/v1/holdings/acme/support/tickets/{id}/events,acme.jesadakorn.com|GET|/api/v1/holdings/acme/support/incidents/{id}/events' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string, origin: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: origin, Cookie: 'session=synthetic', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
    const evidence = '/api/v1/holdings/acme/support/evidence?id=ticket-1';
    const policyWork = '/api/v1/holdings/acme/support/sla/policies/work';
    const policy = '/api/v1/holdings/acme/support/sla/policies/policy-1';
    const ticketEvents = '/api/v1/holdings/acme/support/tickets/ticket-1/events';
    const incidentEvents = '/api/v1/holdings/acme/support/incidents/incident-1/events';
    expect((await send(acme, evidence, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, policyWork, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, policy, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, ticketEvents, 'GET', `https://${acme}`)).status).toBe(200);
    expect((await send(acme, incidentEvents, 'GET', `https://${acme}`)).status).toBe(200);
    expect(calls).toEqual([
      { host: acme, method: 'GET', transport: 'public', url: evidence },
      { host: acme, method: 'GET', transport: 'public', url: policyWork },
      { host: acme, method: 'GET', transport: 'public', url: policy },
      { host: acme, method: 'GET', transport: 'public', url: ticketEvents },
      { host: acme, method: 'GET', transport: 'public', url: incidentEvents },
    ]);
    expect((await send(acme, evidence, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(acme, policyWork, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(acme, ticketEvents, 'POST', `https://${acme}`)).status).toBe(404);
    expect((await send(northstar, '/api/v1/holdings/northstar/support/evidence', 'GET', `https://${northstar}`)).status).toBe(404);
    expect((await send(northstar, '/api/v1/holdings/northstar/support/tickets/ticket-1/events', 'GET', `https://${northstar}`)).status).toBe(404);
    expect(calls).toHaveLength(5);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('dispatches registered inventory reads and forwards the transfer list read without injected context user', async () => {
  await free(3104);
  const checkedIn = JSON.parse(await readFile(fileURLToPath(new URL('../../../scripts/local/native-api-paths.json', import.meta.url)), 'utf8')) as { holdingPaths: Array<{ method: string; path: string }> };
  for (const entry of [
    { method: 'GET', path: 'inventory/availability' },
    { method: 'GET', path: 'inventory/availability/{warehouse_id}/{product_id}' },
    { method: 'GET', path: 'inventory/movements' },
    { method: 'GET', path: 'inventory/movements/{id}' },
    { method: 'GET', path: 'inventory/stock-register' },
    { method: 'GET', path: 'inventory/receipts/{order_id}' },
    { method: 'POST', path: 'inventory/native-transfer-list/read' },
    { method: 'POST', path: 'inventory/native-transfer-detail/read' },
  ]) expect(checkedIn.holdingPaths).toContainEqual(entry);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-supply-inventory-dispatch-')));
  const calls: Array<{ assignment?: string; company?: string; method?: string; modules?: string; revision?: string; transport?: string; url?: string; user?: string }> = [];
  let contextCalls = 0;
  const contextRequested: Array<string | undefined> = [];
  const owner = createServer((req, res) => {
    if (req.url?.startsWith('/internal/session-context')) {
      contextCalls++;
      contextRequested.push(req.headers['x-erpx-requested-company'] as string | undefined);
      if (req.headers['x-erpx-requested-company'] !== 'acme-co') {
        res.writeHead(409, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ error: { code: 'WORK_CONTEXT_CHANGED', message: 'Your work role changed. Reload and review before retrying.' } }));
        return;
      }
      req.resume();
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ data: { companyId: 'acme-co', holdingId: 'acme', userId: 'native-user', assignmentId: 'assignment-1', revision: 1, assignmentVersion: 2, role: 'holding_owner', assignmentScopeKind: 'holding', modules: ['procurement', 'supply'] } }));
      return;
    }
    calls.push({ method: req.method, url: req.url, company: req.headers['x-erpx-context-company'] as string | undefined, assignment: req.headers['x-erpx-context-assignment'] as string | undefined, revision: req.headers['x-erpx-context-revision'] as string | undefined, user: req.headers['x-erpx-context-user'] as string | undefined, modules: req.headers['x-erpx-context-modules'] as string | undefined, transport: req.headers['x-erpx-api-transport'] as string | undefined });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true, data: {} }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3297]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/inventory/availability,acme.jesadakorn.com|GET|/api/v1/holdings/acme/inventory/availability/{warehouse_id}/{product_id},acme.jesadakorn.com|GET|/api/v1/holdings/acme/inventory/movements,acme.jesadakorn.com|GET|/api/v1/holdings/acme/inventory/movements/{id},acme.jesadakorn.com|GET|/api/v1/holdings/acme/inventory/stock-register,acme.jesadakorn.com|GET|/api/v1/holdings/acme/inventory/receipts/{order_id},acme.jesadakorn.com|POST|/api/v1/holdings/acme/inventory/native-transfer-list/read,acme.jesadakorn.com|POST|/api/v1/holdings/acme/inventory/native-transfer-detail/read' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: `https://${host}`, Cookie: 'session=synthetic', 'x-erpx-context-company': 'acme-co', 'x-erpx-context-assignment': 'assignment-1', 'x-erpx-context-revision': '1', 'x-erpx-context-assignment-version': '2', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
    const avail = '/api/v1/holdings/acme/inventory/availability';
    const movements = '/api/v1/holdings/acme/inventory/movements';
    const register = '/api/v1/holdings/acme/inventory/stock-register';
    const transferList = '/api/v1/holdings/acme/inventory/native-transfer-list/read';
    const transferDetail = '/api/v1/holdings/acme/inventory/native-transfer-detail/read';
    expect((await send(acme, avail, 'GET')).status).toBe(200);
    expect((await send(acme, movements, 'GET')).status).toBe(200);
    expect((await send(acme, movements + '?cursor=cursor-575', 'GET')).status).toBe(200);
    expect((await send(acme, register, 'GET')).status).toBe(200);
    expect((await send(acme, avail + '/warehouse-1/product-1', 'GET')).status).toBe(200);
    expect((await send(acme, movements + '/movement-1', 'GET')).status).toBe(200);
    expect((await send(acme, '/api/v1/holdings/acme/inventory/receipts/order-1', 'GET')).status).toBe(200);
    expect((await send(acme, transferList, 'POST')).status).toBe(200);
    expect((await send(acme, transferDetail, 'POST')).status).toBe(200);
    expect(contextCalls).toBe(7);
    expect(contextRequested).toEqual(Array(7).fill('acme-co'));
    expect(calls).toEqual([
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', revision: '1', transport: 'public', url: avail, user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', revision: '1', transport: 'public', url: movements, user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', revision: '1', transport: 'public', url: movements + '?cursor=cursor-575', user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', revision: '1', transport: 'public', url: register, user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', revision: '1', transport: 'public', url: avail + '/warehouse-1/product-1', user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', revision: '1', transport: 'public', url: movements + '/movement-1', user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'GET', modules: 'procurement,supply', revision: '1', transport: 'public', url: '/api/v1/holdings/acme/inventory/receipts/order-1', user: 'native-user' },
      { assignment: 'assignment-1', company: 'acme-co', method: 'POST', modules: undefined, revision: '1', transport: 'public', url: transferList, user: undefined },
      { assignment: 'assignment-1', company: 'acme-co', method: 'POST', modules: undefined, revision: '1', transport: 'public', url: transferDetail, user: undefined },
    ]);
    expect((await send(acme, avail, 'POST')).status).toBe(404);
    expect((await send(northstar, avail, 'GET')).status).toBe(404);
    expect(calls).toHaveLength(9);
    expect(contextCalls).toBe(7);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('dispatches registered supplementary-menu published reads and keeps registered post paths ahead of the feed rewrite', async () => {
  await free(3104);
  const checkedIn = JSON.parse(await readFile(fileURLToPath(new URL('../../../scripts/local/native-api-paths.json', import.meta.url)), 'utf8')) as { holdingPaths: Array<{ method: string; path: string }> };
  for (const entry of [
    { method: 'GET', path: 'agent/supplementary-menus/published' },
    { method: 'GET', path: 'agent/supplementary-menus/{id}/published' },
    { method: 'GET', path: 'posts/{id}/comments' },
  ]) expect(checkedIn.holdingPaths).toContainEqual(entry);
  const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-apps-posts-dispatch-')));
  const calls: Array<{ method?: string; modules?: string; transport?: string; url?: string; user?: string }> = [];
  let contextCalls = 0;
  const owner = createServer((req, res) => {
    if (req.url?.startsWith('/internal/session-context')) {
      contextCalls++;
      req.resume();
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ data: { companyId: 'acme-co', holdingId: 'acme', userId: 'native-user', assignmentId: 'assignment-1', revision: 1, assignmentVersion: 2, role: 'holding_owner', assignmentScopeKind: 'holding', modules: ['apps'] } }));
      return;
    }
    calls.push({ method: req.method, url: req.url, user: req.headers['x-erpx-context-user'] as string | undefined, modules: req.headers['x-erpx-context-modules'] as string | undefined, transport: req.headers['x-erpx-api-transport'] as string | undefined });
    req.resume();
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ status: true, data: {} }));
  });
  await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
  const ownerAddress = owner.address();
  if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
  let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
  try {
    await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
    gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
      appPorts: new Map([['account', 3297]]),
      environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_REWRITES: '/posts/=/feed/', ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/agent/supplementary-menus/published,acme.jesadakorn.com|GET|/api/v1/holdings/acme/agent/supplementary-menus/{id}/published,acme.jesadakorn.com|GET|/api/v1/holdings/acme/posts/{id}/revisions,acme.jesadakorn.com|GET|/api/v1/holdings/acme/posts/{id},acme.jesadakorn.com|POST|/api/v1/holdings/acme/posts/{id},acme.jesadakorn.com|GET|/api/v1/holdings/acme/posts/{id}/comments' },
      settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
    const send = (host: string, path: string, method: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const payload = method === 'POST' ? '{}' : undefined;
      const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: `https://${host}`, Cookie: 'session=synthetic', 'x-erpx-context-company': 'acme-co', 'x-erpx-context-assignment': 'assignment-1', 'x-erpx-context-revision': '1', 'x-erpx-context-assignment-version': '2', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
        let text = '';
        res.on('data', chunk => { text += chunk; });
        res.once('end', () => resolve({ status: res.statusCode!, body: text }));
      });
      req.once('error', reject);
      req.end(payload);
    });
    const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
    const base = '/api/v1/holdings/acme';
    expect((await send(acme, `${base}/agent/supplementary-menus/published`, 'GET')).status).toBe(200);
    expect((await send(acme, `${base}/agent/supplementary-menus/menu-1/published`, 'GET')).status).toBe(200);
    expect((await send(acme, `${base}/posts/post-1`, 'GET')).status).toBe(200);
    expect((await send(acme, `${base}/posts/post-1`, 'POST')).status).toBe(200);
    expect((await send(acme, `${base}/posts/post-1/comments`, 'GET')).status).toBe(200);
    expect((await send(acme, `${base}/posts/post-1/revisions`, 'GET')).status).toBe(200);
    expect((await send(acme, `${base}/feed`, 'GET')).status).toBe(200);
    expect(contextCalls).toBe(7);
    expect(calls).toEqual([
      { method: 'GET', modules: 'apps', transport: 'public', url: `${base}/agent/supplementary-menus/published`, user: 'native-user' },
      { method: 'GET', modules: 'apps', transport: 'public', url: `${base}/agent/supplementary-menus/menu-1/published`, user: 'native-user' },
      { method: 'GET', modules: 'apps', transport: 'public', url: `${base}/posts/post-1`, user: 'native-user' },
      { method: 'POST', modules: 'apps', transport: 'public', url: `${base}/posts/post-1`, user: 'native-user' },
      { method: 'GET', modules: 'apps', transport: 'public', url: `${base}/posts/post-1/comments`, user: 'native-user' },
      { method: 'GET', modules: 'apps', transport: 'public', url: `${base}/posts/post-1/revisions`, user: 'native-user' },
      { method: 'GET', modules: 'apps', transport: 'public', url: `${base}/feed`, user: 'native-user' },
    ]);
    expect((await send(acme, `${base}/agent/supplementary-menus/published`, 'POST')).status).toBe(404);
    expect((await send(acme, `${base}/posts/post-1/unknown-action`, 'GET')).status).toBe(404);
    expect((await send(northstar, `${base}/posts/post-1`, 'GET')).status).toBe(404);
    expect(calls).toHaveLength(7);
    expect(contextCalls).toBe(7);
  } finally {
    await gateway?.close();
    owner.closeAllConnections();
    await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
    await rm(root, { recursive: true, force: true });
  }
}, 15_000);
it('forwards business-readiness with a gateway-derived holding scope stamp only for holding assignments', async () => {
  const run = async (contextData: Record<string, unknown>, assignmentsData?: Record<string, unknown>) => {
    await free(3104);
    const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-readiness-scope-dispatch-')));
    const calls: Array<{ method?: string; scope?: string; transport?: string; url?: string; user?: string }> = [];
    const owner = createServer((req, res) => {
      if (req.url?.startsWith('/internal/session-context')) {
        req.resume();
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ data: contextData }));
        return;
      }
      if (assignmentsData !== undefined && req.url?.startsWith('/api/v1/holdings/acme/assignments/active')) {
        req.resume();
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ data: assignmentsData }));
        return;
      }
      calls.push({ method: req.method, scope: req.headers['x-erpx-context-scope'] as string | undefined, transport: req.headers['x-erpx-api-transport'] as string | undefined, url: req.url, user: req.headers['x-erpx-context-user'] as string | undefined });
      req.resume();
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ status: true, data: {} }));
    });
    await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
    const ownerAddress = owner.address();
    if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
    let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
    try {
      await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
      gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
        appPorts: new Map([['account', 3298]]),
        environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/business-readiness,acme.jesadakorn.com|GET|/api/v1/holdings/acme/business-readiness/releases,acme.jesadakorn.com|GET|/api/v1/holdings/acme/workflow/approvals' },
        settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
      const send = (host: string, path: string, method: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
        const payload = method === 'POST' ? '{}' : undefined;
        const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: `https://${host}`, Cookie: 'session=synthetic', 'x-erpx-context-company': 'acme-co', 'x-erpx-context-assignment': 'assignment-1', 'x-erpx-context-revision': '1', 'x-erpx-context-assignment-version': '2', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
          let text = '';
          res.on('data', chunk => { text += chunk; });
          res.once('end', () => resolve({ status: res.statusCode!, body: text }));
        });
        req.once('error', reject);
        req.end(payload);
      });
      const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
      const readiness = '/api/v1/holdings/acme/business-readiness';
      expect((await send(acme, readiness, 'GET')).status).toBe(200);
      expect((await send(acme, '/api/v1/holdings/acme/workflow/approvals', 'GET')).status).toBe(200);
      expect((await send(acme, readiness + '/releases', 'GET')).status).toBe(200);
      expect((await send(acme, readiness, 'POST')).status).toBe(404);
      expect((await send(northstar, '/api/v1/holdings/northstar/business-readiness', 'GET')).status).toBe(404);
      expect(calls).toHaveLength(3);
      return calls;
    } finally {
      await gateway?.close();
      owner.closeAllConnections();
      await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
      await rm(root, { recursive: true, force: true });
    }
  };
  const base = { companyId: 'acme-co', holdingId: 'acme', userId: 'native-user', assignmentId: 'assignment-1', revision: 1, assignmentVersion: 2, modules: [] };
  const holdingCalls = await run({ ...base, role: 'holding_owner', assignmentScopeKind: 'holding' });
  expect(holdingCalls).toEqual([
    { method: 'GET', scope: 'holding', transport: 'public', url: '/api/v1/holdings/acme/business-readiness', user: 'native-user' },
    { method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/workflow/approvals', user: 'native-user' },
    { method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/business-readiness/releases', user: 'native-user' },
  ]);
  const branchCalls = await run({ ...base, role: 'operations_manager', assignmentScopeKind: 'branch', branchId: 'branch-1', scopeNodeId: 'branch-1' });
  expect(branchCalls[0]).toEqual({ method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/business-readiness', user: 'native-user' });
  const liveBase = { ...base, branchSlug: null, departmentSlug: null };
  const liveOption = (overrides: Record<string, unknown>) => ({ id: 'assignment-1', version: 2, role: 'holding_owner', companyId: 'acme-co', branchId: null, modules: [] as string[], scopeKind: 'holding', scopeNodeId: null, label: 'Holding owner', validUntil: 1893456000000, branchSlug: null, departmentSlug: null, href: '/holdings/acme/home', ...overrides });
  const liveAssignments = (option: Record<string, unknown>) => ({ valid: true, revision: 1, assignmentVersion: 2, assignmentId: 'assignment-1', companyId: 'acme-co', userId: 'native-user', options: [option] });
  const liveHoldingCalls = await run(liveBase, liveAssignments(liveOption({})));
  expect(liveHoldingCalls).toEqual([
    { method: 'GET', scope: 'holding', transport: 'public', url: '/api/v1/holdings/acme/business-readiness', user: 'native-user' },
    { method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/workflow/approvals', user: 'native-user' },
    { method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/business-readiness/releases', user: 'native-user' },
  ]);
  const liveBranchCalls = await run(liveBase, liveAssignments(liveOption({ role: 'operations_manager', scopeKind: 'branch', branchId: 'branch-1', scopeNodeId: 'branch-1', branchSlug: 'bangkok', href: '/holdings/acme/branches/bangkok/home' })));
  expect(liveBranchCalls[0]).toEqual({ method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/business-readiness', user: 'native-user' });
}, 30_000);

it('strips query only for exact GET business-readiness and keeps the holding stamp', async () => {
  const run = async (contextData: Record<string, unknown>) => {
    await free(3104);
    const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-readiness-query-dispatch-')));
    const calls: Array<{ method?: string; scope?: string; transport?: string; url?: string; user?: string }> = [];
    const owner = createServer((req, res) => {
      if (req.url?.startsWith('/internal/session-context')) {
        req.resume();
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ data: contextData }));
        return;
      }
      calls.push({ method: req.method, scope: req.headers['x-erpx-context-scope'] as string | undefined, transport: req.headers['x-erpx-api-transport'] as string | undefined, url: req.url, user: req.headers['x-erpx-context-user'] as string | undefined });
      req.resume();
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ status: true, data: {} }));
    });
    await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
    const ownerAddress = owner.address();
    if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
    let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
    try {
      await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
      gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
        appPorts: new Map([['account', 3298]]),
        environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/business-readiness,acme.jesadakorn.com|GET|/api/v1/holdings/acme/business-readiness/releases,acme.jesadakorn.com|GET|/api/v1/holdings/acme/workflow/approvals' },
        settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
      const send = (host: string, path: string, method: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
        const payload = method === 'POST' ? '{}' : undefined;
        const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: `https://${host}`, Cookie: 'session=synthetic', 'x-erpx-context-company': 'acme-co', 'x-erpx-context-assignment': 'assignment-1', 'x-erpx-context-revision': '1', 'x-erpx-context-assignment-version': '2', ...(payload === undefined ? {} : { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(payload)) }) } }, res => {
          let text = '';
          res.on('data', chunk => { text += chunk; });
          res.once('end', () => resolve({ status: res.statusCode!, body: text }));
        });
        req.once('error', reject);
        req.end(payload);
      });
      const acme = 'acme.jesadakorn.com', northstar = 'northstar.jesadakorn.com';
      const readiness = '/api/v1/holdings/acme/business-readiness';
      expect((await send(acme, readiness + '?debug=1&x=2', 'GET')).status).toBe(200);
      expect((await send(acme, readiness + '?', 'GET')).status).toBe(200);
      expect((await send(acme, readiness + '/releases?debug=1', 'GET')).status).toBe(200);
      expect((await send(acme, '/api/v1/holdings/acme/workflow/approvals?debug=1', 'GET')).status).toBe(200);
      expect((await send(acme, readiness + '/?debug=1', 'GET')).status).toBe(404);
      expect((await send(acme, readiness + '?debug=1', 'POST')).status).toBe(404);
      expect((await send(northstar, '/api/v1/holdings/northstar/business-readiness?debug=1', 'GET')).status).toBe(404);
      expect(calls).toHaveLength(4);
      return calls;
    } finally {
      await gateway?.close();
      owner.closeAllConnections();
      await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
      await rm(root, { recursive: true, force: true });
    }
  };
  const base = { companyId: 'acme-co', holdingId: 'acme', userId: 'native-user', assignmentId: 'assignment-1', revision: 1, assignmentVersion: 2, modules: [] };
  const holdingCalls = await run({ ...base, role: 'holding_owner', assignmentScopeKind: 'holding' });
  expect(holdingCalls).toEqual([
    { method: 'GET', scope: 'holding', transport: 'public', url: '/api/v1/holdings/acme/business-readiness', user: 'native-user' },
    { method: 'GET', scope: 'holding', transport: 'public', url: '/api/v1/holdings/acme/business-readiness', user: 'native-user' },
    { method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/business-readiness/releases?debug=1', user: 'native-user' },
    { method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/workflow/approvals?debug=1', user: 'native-user' },
  ]);
  const branchCalls = await run({ ...base, role: 'operations_manager', assignmentScopeKind: 'branch', branchId: 'branch-1', scopeNodeId: 'branch-1' });
  expect(branchCalls).toEqual([
    { method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/business-readiness', user: 'native-user' },
    { method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/business-readiness', user: 'native-user' },
    { method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/business-readiness/releases?debug=1', user: 'native-user' },
    { method: 'GET', scope: undefined, transport: 'public', url: '/api/v1/holdings/acme/workflow/approvals?debug=1', user: 'native-user' },
  ]);
}, 30_000);

it('stamps holding usage scope only for billing-authorized owner and branch assignments', async () => {
  const run = async (contextData: Record<string, unknown>, assignmentsData?: Record<string, unknown>, workctxData?: Record<string, unknown>) => {
    await free(3104);
    const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-usage-scope-dispatch-')));
    const calls: Array<{ method?: string; scope?: string; branch?: string; url?: string; user?: string }> = [];
    const fetches = { assignments: 0, workctx: 0 };
    const owner = createServer((req, res) => {
      if (req.url?.startsWith('/internal/session-context')) {
        req.resume();
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ data: contextData }));
        return;
      }
      if (req.url?.startsWith('/api/v1/holdings/acme/assignments/active')) {
        fetches.assignments += 1;
        req.resume();
        if (assignmentsData === undefined) { res.writeHead(404, { 'Content-Type': 'application/json' }); res.end(JSON.stringify({ error: { code: 'NOT_FOUND', message: 'Not found.' } })); return; }
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ data: assignmentsData }));
        return;
      }
      if (req.url?.startsWith('/api/v1/holdings/acme/field-service/work-roles/context')) {
        fetches.workctx += 1;
        req.resume();
        if (workctxData === undefined) { res.writeHead(404, { 'Content-Type': 'application/json' }); res.end(JSON.stringify({ error: { code: 'NOT_FOUND', message: 'Not found.' } })); return; }
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ data: workctxData }));
        return;
      }
      calls.push({ method: req.method, scope: req.headers['x-erpx-context-scope'] as string | undefined, branch: req.headers['x-erpx-context-branch'] as string | undefined, url: req.url, user: req.headers['x-erpx-context-user'] as string | undefined });
      req.resume();
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ status: true, data: {} }));
    });
    await new Promise<void>((resolve, reject) => { owner.once('error', reject); owner.listen(0, '127.0.0.1', resolve); });
    const ownerAddress = owner.address();
    if (!ownerAddress || typeof ownerAddress === 'string') throw new Error('EXPECTED_OWNER_LISTENER');
    let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
    try {
      await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
      gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
        appPorts: new Map([['account', 3298]]),
        environment: { PATH: process.env.PATH, NODE_ENV: 'development', ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ERPX_DEV_NATIVE_API: `http://127.0.0.1:${ownerAddress.port}`, ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/usage,acme.jesadakorn.com|GET|/api/v1/holdings/acme/workflow/approvals' },
        settings: () => ({ version: 1, activeApps: ['account'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
      const send = (host: string, path: string, method: string) => new Promise<{ status: number; body: string }>((resolve, reject) => {
        const req = request({ host: '127.0.0.1', port: 3104, path, method, agent: false, headers: { Host: host, Origin: `https://${host}`, Cookie: 'session=synthetic', 'x-erpx-context-company': 'acme-co', 'x-erpx-context-assignment': 'assignment-1', 'x-erpx-context-revision': '1', 'x-erpx-context-assignment-version': '2' } }, res => {
          let text = '';
          res.on('data', chunk => { text += chunk; });
          res.once('end', () => resolve({ status: res.statusCode!, body: text }));
        });
        req.once('error', reject);
        req.end();
      });
      const acme = 'acme.jesadakorn.com';
      const usage = '/api/v1/holdings/acme/usage';
      const ownerStatus = (await send(acme, usage, 'GET')).status;
      const siblingStatus = (await send(acme, '/api/v1/holdings/acme/workflow/approvals', 'GET')).status;
      return { calls, fetches, ownerStatus, siblingStatus };
    } finally {
      await gateway?.close();
      owner.closeAllConnections();
      await new Promise<void>((resolve, reject) => owner.close(error => error ? reject(error) : resolve()));
      await rm(root, { recursive: true, force: true });
    }
  };
  const liveBase = { holdingId: 'acme', companyId: 'acme-co', assignmentId: 'assignment-1', revision: 1, assignmentVersion: 2, branchSlug: null, departmentSlug: null, userId: 'native-user', modules: [] as string[] };
  const liveOption = (overrides: Record<string, unknown>) => ({ id: 'assignment-1', version: 2, role: 'holding_owner', companyId: 'acme-co', branchId: null, modules: [] as string[], scopeKind: 'holding', scopeNodeId: null, label: 'Holding owner', validUntil: 1893456000000, branchSlug: null, departmentSlug: null, href: '/holdings/acme/home', ...overrides });
  const liveAssignments = (option: Record<string, unknown>) => ({ valid: true, revision: 1, assignmentVersion: 2, assignmentId: 'assignment-1', companyId: 'acme-co', userId: 'native-user', options: [option] });
  const liveWorkctxOption = (option: Record<string, unknown>) => { const { href, ...rest } = option; void href; return rest; };
  const liveWorkctx = (option: Record<string, unknown>, permissions: string[], selectionVersion = 2) => ({
    holdingId: 'acme', holdingName: 'Acme', companyId: 'acme-co', companyName: 'Acme Co', companySlug: 'acme-co',
    userId: 'native-user', sessionId: 'session-synthetic', expiresAt: 1893456000000, branchName: null, departmentName: null,
    workspaces: [{ kind: 'holding', id: 'acme', label: 'Acme', branchSlug: null, departmentSlug: null, inherited: false }],
    context: { iam: { roleRevision: 1, identityVersion: 1, permissions, grantablePermissions: [] as string[], principalId: 'synthetic', personId: null, personUserIds: ['native-user'], hrAppointmentVersion: null, emergencyUntil: null, freshUntil: null }, modules: [] as string[], sections: [{ id: 'synthetic', label: 'Synthetic' }], beta: false, expiresAt: 1893456000000 },
    options: [liveWorkctxOption(option)],
    selection: { assignmentId: 'assignment-1', assignmentVersion: selectionVersion, revision: 1, expiresAt: 1893456000000 },
    valid: true, branchId: null, departmentId: null, branchSlug: null, departmentSlug: null,
  });
  const ownerOption = liveOption({});
  const ownerRun = await run(liveBase, liveAssignments(ownerOption), liveWorkctx(ownerOption, ['billing.usage.read', 'organization.manage']));
  expect(ownerRun.ownerStatus).toBe(200);
  expect(ownerRun.siblingStatus).toBe(200);
  expect(ownerRun.calls).toEqual([
    { method: 'GET', scope: 'holding', branch: undefined, url: '/api/v1/holdings/acme/usage', user: 'native-user' },
    { method: 'GET', scope: undefined, branch: undefined, url: '/api/v1/holdings/acme/workflow/approvals', user: 'native-user' },
  ]);
  expect(ownerRun.fetches).toEqual({ assignments: 1, workctx: 1 });
  const deniedRun = await run(liveBase, liveAssignments(ownerOption), liveWorkctx(ownerOption, ['organization.manage']));
  expect(deniedRun.ownerStatus).toBe(403);
  expect(deniedRun.calls).toEqual([
    { method: 'GET', scope: undefined, branch: undefined, url: '/api/v1/holdings/acme/workflow/approvals', user: 'native-user' },
  ]);
  const branchOption = liveOption({ role: 'operations_manager', scopeKind: 'branch', branchId: 'branch-1', scopeNodeId: 'branch-1', branchSlug: 'bangkok', label: 'Operations manager', href: '/holdings/acme/branches/bangkok/home' });
  const branchRun = await run(liveBase, liveAssignments(branchOption), liveWorkctx(branchOption, ['billing.usage.read']));
  expect(branchRun.ownerStatus).toBe(200);
  expect(branchRun.calls[0]).toEqual({ method: 'GET', scope: 'branch', branch: 'branch-1', url: '/api/v1/holdings/acme/usage', user: 'native-user' });
  const mismatchRun = await run(liveBase, liveAssignments(ownerOption), liveWorkctx(ownerOption, ['billing.usage.read'], 9));
  expect(mismatchRun.ownerStatus).toBe(403);
  expect(mismatchRun.calls).toEqual([
    { method: 'GET', scope: undefined, branch: undefined, url: '/api/v1/holdings/acme/workflow/approvals', user: 'native-user' },
  ]);
  const stubRun = await run({ holdingId: 'acme', companyId: 'acme-co', assignmentId: 'assignment-1', revision: 1, assignmentVersion: 2, userId: 'native-user', modules: [], role: 'holding_owner', assignmentScopeKind: 'holding', billingUsageRead: true });
  expect(stubRun.ownerStatus).toBe(200);
  expect(stubRun.calls[0]).toEqual({ method: 'GET', scope: 'holding', branch: undefined, url: '/api/v1/holdings/acme/usage', user: 'native-user' });
  expect(stubRun.fetches).toEqual({ assignments: 0, workctx: 0 });
}, 60_000);

it('compiled gateway rejects cross-holding native requests', async () => {
  const { startCompiledWorkspaceGateway } = await import('../../../scripts/local/compiled-workspace-gateway');
  const profileKeys = ['NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE', 'ERPX_NATIVE_ORIGIN_PROFILE'] as const;
  const savedProfiles = profileKeys.map(key => process.env[key]);
  for (const key of profileKeys) delete process.env[key];
  const calls: Array<{ method: string | undefined; url: string | undefined }> = [];
  const upgrades: Array<{ url: string | undefined }> = [];
  const upgradeSockets = new Set<Socket>();
  const backend = createServer((req, res) => {
    calls.push({ method: req.method, url: req.url });
    req.resume();
    req.once('end', () => { res.writeHead(200, { 'Content-Type': 'application/json' }); res.end('{"ok":true}'); });
  });
  backend.on('upgrade', (req, socket) => {
    upgrades.push({ url: req.url });
    const backendSocket = socket as unknown as Socket;
    upgradeSockets.add(backendSocket);
    backendSocket.once('close', () => upgradeSockets.delete(backendSocket));
    backendSocket.on('error', () => backendSocket.destroy());
    backendSocket.once('end', () => backendSocket.destroy());
    backendSocket.write('HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n');
  });
  let gateway: Awaited<ReturnType<typeof startCompiledWorkspaceGateway>> | undefined;
  try {
    await new Promise<void>((resolve, reject) => { backend.once('error', reject); backend.listen(0, '127.0.0.1', resolve); });
    const apiAddress = backend.address();
    if (!apiAddress || typeof apiAddress === 'string') throw new Error('BACKEND_PORT_UNAVAILABLE');
    const probe = createServer();
    await new Promise<void>((resolve, reject) => { probe.once('error', reject); probe.listen(0, '127.0.0.1', resolve); });
    const probeAddress = probe.address();
    await new Promise<void>(resolve => probe.close(() => resolve()));
    if (!probeAddress || typeof probeAddress === 'string') throw new Error('GATEWAY_PORT_UNAVAILABLE');
    const routing = compiledRouting();
    const send = (host: string, method: string, path: string, headers: Record<string, string> = {}) => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const req = request({ host: '127.0.0.1', port: probeAddress.port, path, method, headers: { Host: host, ...headers }, agent: false }, res => {
        let body = ''; res.on('data', chunk => body += chunk); res.once('end', () => resolve({ status: res.statusCode!, body }));
      });
      req.once('error', reject); req.end(method === 'POST' ? '{"ping":true}' : undefined);
    });
    const upgrade = (path: string) => new Promise<string>((resolve, reject) => {
      const socket = connect(probeAddress.port, '127.0.0.1');
      upgradeSockets.add(socket);
      let text = '', settled = false;
      const timer = setTimeout(() => finish(new Error('UPGRADE_FIXTURE_TIMEOUT')), 5000);
      function finish(error?: Error, result?: string) {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        upgradeSockets.delete(socket);
        socket.destroy();
        if (error) reject(error); else resolve(result ?? text);
      }
      socket.once('error', error => finish(error));
      socket.once('connect', () => socket.write(`GET ${path} HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nOrigin: https://acme.jesadakorn.com\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nCookie: fixture-session=1\r\n\r\n`));
      socket.on('data', chunk => { text += chunk; if (text.includes('\r\n\r\n')) finish(undefined, text); });
      socket.once('end', () => finish());
      socket.once('close', () => finish());
    });
    gateway = await startCompiledWorkspaceGateway({ ...routing, hosts: { ...routing.hosts, 'acme.jesadakorn.com': 'apps', 'northstar.jesadakorn.com': 'apps' }, api: apiAddress.port }, probeAddress.port);
    const cookie = { Cookie: 'fixture-session=1' };
    const crossPaths = [
      '/api/v1/holdings/northstar/fixture/ping',
      '/api/v1/holdings/acme/../northstar/fixture/ping',
      '/api/v1/holdings/acme/%2e%2e/northstar/fixture/ping',
      '/api/v1/holdings/acme%2f..%2fnorthstar/fixture/ping',
      '/api/v1/holdings/acme%5c..%5cnorthstar/fixture/ping',
      '/api/v1/holdings%2fnorthstar%2ffixture%2fping',
      '/api/v1/holdings/northstar%2ffixture%2fping',
    ];
    for (const path of crossPaths) expect((await send('acme.jesadakorn.com', 'GET', path, cookie)).status).toBe(404);
    expect((await send('acme.jesadakorn.com', 'POST', crossPaths[0]!, cookie)).status).toBe(404);
    expect(calls).toEqual([]);
    for (const path of [crossPaths[0]!, crossPaths[2]!, crossPaths[3]!]) expect(await upgrade(path)).toContain('HTTP/1.1 404');
    expect(calls).toEqual([]);
    expect(upgrades).toEqual([]);
    expect(await send('acme.jesadakorn.com', 'GET', '/api/v1/holdings/acme/fixture/ping')).toEqual({ status: 200, body: '{"ok":true}' });
    expect(calls).toEqual([{ method: 'GET', url: '/api/v1/holdings/acme/fixture/ping' }]);
    expect(await upgrade('/api/v1/holdings/acme/fixture/ping')).toContain('HTTP/1.1 101');
    expect(upgrades).toEqual([{ url: '/api/v1/holdings/acme/fixture/ping' }]);
    expect(calls).toEqual([{ method: 'GET', url: '/api/v1/holdings/acme/fixture/ping' }]);
  } finally {
    for (const socket of [...upgradeSockets]) socket.destroy();
    upgradeSockets.clear();
    try {
      await gateway?.close();
    } finally {
      backend.closeAllConnections();
      await new Promise<void>(resolve => backend.close(() => resolve()));
      profileKeys.forEach((key, index) => { if (savedProfiles[index] === undefined) delete process.env[key]; else process.env[key] = savedProfiles[index]; });
    }
  }
}, 15_000);
it('injects the scoped native Marketing read config into the Forms child only from the loopback development gateway', async () => {
  const script = `const{createServer}=require('node:http');if(process.env.ERPX_APP_ID!=='forms')process.exit(2);createServer((req,res)=>{res.setHeader('X-ERPX-App','forms');res.setHeader('Content-Type','application/json');res.end(JSON.stringify({appId:process.env.ERPX_APP_ID??null,read:process.env.ERPX_NATIVE_MARKETING_READ_CONFIG??null,marketing:process.env.ERPX_NATIVE_MARKETING_CONFIG??null,lead:process.env.ERPX_NATIVE_MARKETING_LEAD_CONFIG??null}));}).listen(Number(process.env.ERPX_APP_PORT),'127.0.0.1');`;
  const launch = async (environment: NodeJS.ProcessEnv) => {
    for (const port of [3104, 3295]) await free(port);
    const root = await realpath(await mkdtemp(join(tmpdir(), 'erpx-forms-read-config-')));
    let gateway: Awaited<ReturnType<typeof startWorkspaceGateway>> | undefined;
    try {
      await mkdir(join(root, 'node_modules/next/dist/bin'), { recursive: true });
      await mkdir(join(root, 'apps/forms'), { recursive: true });
      await writeFile(join(root, 'package.json'), JSON.stringify({ name: 'erpx' }));
      await writeFile(join(root, 'node_modules/next/package.json'), JSON.stringify({ name: 'next', type: 'commonjs' }));
      await writeFile(join(root, 'node_modules/next/dist/bin/next'), script);
      gateway = await startWorkspaceGateway({ root, node: process.execPath, port: 3104, preview: false, fallback: null,
        appPorts: new Map([['forms', 3295]]),
        environment: { PATH: process.env.PATH, ERPX_HOLDING_ROUTING: 'enabled', ERPX_ENVIRONMENT: 'local', ERPX_PRODUCT_ENVIRONMENT: 'development', ...environment, NODE_ENV: 'development' },
        settings: () => ({ version: 1, activeApps: ['forms'], maxApps: 1, idleMinutes: 10, bundlers: {}, defaultBundler: 'webpack' }) });
      await gateway.prewarm('forms');
      const portal = activeHoldingHosts().find(holding => holding.holdingId === 'h001')!;
      const result = await get(3104, portal.hostname, `/forms/${portal.holdingSlug}/form-1`);
      expect(result.status).toBe(200);
      return JSON.parse(result.body) as { appId: string | null; read: string | null; marketing: string | null; lead: string | null };
    } finally { await gateway?.close(); await rm(root, { recursive: true, force: true }); }
  };
  const baseEnv = { ERPX_DEV_NATIVE_API: 'http://127.0.0.1:3411' } as unknown as NodeJS.ProcessEnv;
  const profileHoldings = activeHoldingHosts().map(({ hostname, holdingSlug, holdingId }) => ({ origin: `https://${hostname}`, holdingSlug, holdingId }));
  const portalHolding = profileHoldings.find(holding => holding.holdingId === 'h001')!;
  const expectedRead = { privateBaseUrl: 'http://127.0.0.1:3411', timeoutMs: 10000, holdings: profileHoldings };
  const expectedLead = { privateBaseUrl: 'http://127.0.0.1:3411', timeoutMs: 10000, holdings: [portalHolding] };
  const synthesized = await launch(baseEnv);
  expect(synthesized.appId).toBe('forms');
  expect(synthesized.marketing).toBeNull();
  expect(JSON.parse(synthesized.read!)).toEqual(expectedRead);
  expect(JSON.parse(synthesized.lead!)).toEqual(expectedLead);
  const explicitRead = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3412', timeoutMs: 5000, holdings: [{ origin: 'https://northstar.jesadakorn.com', holdingSlug: 'northstar', holdingId: 'h002' }] });
  const explicitMarketing = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3413', timeoutMs: 6000, holdings: [{ origin: 'https://northstar.jesadakorn.com', holdingSlug: 'northstar', holdingId: 'h002' }] });
  const explicit = await launch({ ...baseEnv, ERPX_NATIVE_MARKETING_READ_CONFIG: explicitRead, ERPX_NATIVE_MARKETING_CONFIG: explicitMarketing });
  expect(explicit.read).toBe(explicitRead);
  expect(explicit.marketing).toBe(explicitMarketing);
  expect(JSON.parse(explicit.lead!)).toEqual(expectedLead);
  const legacy = await launch({ ...baseEnv, ERPX_NATIVE_MARKETING_CONFIG: explicitMarketing });
  expect(legacy.read).toBeNull();
  expect(legacy.marketing).toBe(explicitMarketing);
  expect(JSON.parse(legacy.lead!)).toEqual(expectedLead);
  const invalid = await launch({ ...baseEnv, ERPX_NATIVE_MARKETING_READ_CONFIG: 'invalid' });
  expect(invalid.read).toBe('invalid');
  expect(invalid.marketing).toBeNull();
  expect(JSON.parse(invalid.lead!)).toEqual(expectedLead);
  for (const nativeApi of [undefined, 'http://localhost:3411', 'http://user:pass@127.0.0.1:3411'] as const) {
    const blocked = await launch((nativeApi === undefined ? {} : { ERPX_DEV_NATIVE_API: nativeApi }) as unknown as NodeJS.ProcessEnv);
    expect(blocked.read).toBeNull();
    expect(blocked.marketing).toBeNull();
    expect(blocked.lead).toBeNull();
  }
}, 60_000);
