import { spawn } from 'node:child_process';
import { appendFile, stat, rename, unlink } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { getRuntime,closeRuntime } from "@erpx/platform-runtime-server/adapters/runtime/env";

const role=process.argv[2];
if(role!=='web'&&role!=='jobs'&&role!=='tunnel')throw new Error('INVALID_SERVICE_ROLE');
const base=process.env.ERPX_HOME??'/Library/Application Support/ERPX';
const envFile=process.env.ERPX_ENV_FILE??'production.env';
if(!/^[A-Za-z0-9][A-Za-z0-9._-]*\.env$/.test(envFile))throw new Error('INVALID_ENV_FILE');
process.loadEnvFile(join(base,'config',envFile));
const port=process.env.ERPX_PORT??'3101';
if(!/^\d{1,5}$/.test(port)||Number(port)<1024||Number(port)>65535)throw new Error('INVALID_ERP_PORT');
const environment={NODE_ENV:'production',ERPX_DATA_DIR:join(base,'data'),ERPX_PROCESS_ROLE:role==='jobs'?'jobs':'app',
  ERPX_DATABASE_MANIFEST:join(base,'data/config',role==='jobs'?'databases-jobs.json':'databases.json'),HOSTNAME:'127.0.0.1',PORT:port} as Record<string,string>;
if(role==='web') environment.ERPX_MIGRATION_DATABASE_MANIFEST=join(base,'data/config','databases-migrations.json');
Object.assign(process.env,environment);
const log=join(base,'logs',`${role}.log`);
let logs=Promise.resolve();
function output(chunk:Buffer){logs=logs.then(async()=>{
  if((await stat(log).catch(()=>({size:0}))).size>5*1024*1024){
    await unlink(`${log}.7`).catch(()=>{});
    for(let i=6;i>=1;i--)await rename(`${log}.${i}`,`${log}.${i+1}`).catch(()=>{});
    await rename(log,`${log}.1`).catch(()=>{});
  }
  await appendFile(log,chunk,{mode:0o600});
}).catch(()=>{});}
let ready=false;
for(let i=0;i<60;i++){
  try{await getRuntime().CONTROL_DB.prepare('SELECT 1').first();ready=true;break;}catch{await new Promise(resolve=>setTimeout(resolve,1000));}
}
await closeRuntime();
if(!ready)throw new Error('DATABASE_NOT_READY');
const current=join(base,'current');
const readiness = role === 'web' ? spawn(join(current,'tools','erpx-operator-readiness'), [], {
  cwd:current, env:process.env, stdio:['ignore','pipe','pipe'],
}) : undefined;
if (readiness) {
  readiness.stderr.on('data', output);
  const lines = createInterface({input:readiness.stdout});
  try {
    process.env.ERPX_OPERATOR_READINESS_ORIGIN = await new Promise<string>((resolve, reject) => {
      const timeout = setTimeout(() => reject(new Error('OPERATOR_READINESS_START_TIMEOUT')), 5000);
      lines.once('line', line => {
        clearTimeout(timeout);
        const match = /^http:\/\/127\.0\.0\.1:([1-9]\d{0,4})$/.exec(line);
        const candidatePort = Number(match?.[1]);
        if (candidatePort > 1023 && candidatePort <= 65535 && candidatePort !== Number(port)) resolve(line);
        else reject(new Error('OPERATOR_READINESS_INVALID_ADDRESS'));
      });
      readiness.once('error', error => { clearTimeout(timeout); reject(error); });
      readiness.once('exit', () => { clearTimeout(timeout); reject(new Error('OPERATOR_READINESS_EXITED')); });
    });
  } catch (error) {
    readiness.kill();
    throw error;
  } finally {
    lines.close();
  }
}
const executable=role==='tunnel'?join(base,'runtime/cloudflared/cloudflared'):process.execPath;
const args=role==='tunnel'?['--no-autoupdate','tunnel','--loglevel','warn','--metrics','127.0.0.1:0','run','--token-file',join(base,'config/tunnel.token')]:[role==='web'?(existsSync(join(current,'entry.mjs'))?'entry.mjs':'server.js'):'tools/jobs.mjs'];
const child=spawn(executable,args,{cwd:current,env:process.env,stdio:['ignore','pipe','pipe']});
child.stdout.on('data',output);child.stderr.on('data',output);
for(const signal of ['SIGINT','SIGTERM'] as const)process.on(signal,()=>{readiness?.kill(signal);child.kill(signal);});
child.on('error',()=>{readiness?.kill();process.exit(1);});
child.on('exit',async code=>{readiness?.kill();await logs;process.exit(code??1);});
