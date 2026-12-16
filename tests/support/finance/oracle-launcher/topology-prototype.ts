/** Dummy-only lifecycle experiment. No database, port or user-selected executable.
 * A process-group leader supervises a watchdog and independent reaper. The
 * reaper owns the dummy child handle. This is not an approved PostgreSQL supervisor.
 */
import {spawn, spawnSync, type ChildProcess} from "node:child_process";
import {fileURLToPath} from "node:url";

type Ready = {type:"ready"; watchdog:number; reaper:number; child:number};
function groupOf(pid:number):number | undefined {
  if (!Number.isSafeInteger(pid) || pid < 2) return undefined;
  const result=spawnSync("/bin/ps",["-p",String(pid),"-o","pgid="],{encoding:"utf8"});
  return result.status===0 ? Number(result.stdout.trim()) : undefined;
}
function ownGroup():boolean { return groupOf(process.pid)===process.pid; }
function exited(p:ChildProcess):Promise<void> {
  return new Promise(resolve=>{
    if(p.exitCode!==null || p.signalCode!==null) return resolve();
    p.once("exit",()=>resolve());
  });
}
function ownGroupExit():never {
  // The group leader is alive for the system call, so this is its own group;
  // no PID from the filesystem, request or previous process is signaled.
  if (!ownGroup()) process.exit(1);
  try { process.kill(-process.pid,"SIGTERM"); } finally { process.exit(1); }
}
export class DummyTopology {
  #leader:ChildProcess;
  #exit:Promise<void>;
  readonly watchdogPid:number;
  readonly childPid:number;
  readonly reaperPid:number;
  private constructor(leader:ChildProcess, ready:Ready) {
    this.#leader=leader; this.#exit=exited(leader);
    this.watchdogPid=ready.watchdog; this.reaperPid=ready.reaper; this.childPid=ready.child;
  }
  static async start():Promise<DummyTopology> {
    const leader=spawn(process.execPath,[fileURLToPath(import.meta.url),"--leader"],
      {detached:true,stdio:["ignore","ignore","ignore","ipc"]});
    try {
      const ready=await new Promise<Ready>((resolve,reject)=>{
        const timer=setTimeout(()=>reject(new Error("DUMMY_TOPOLOGY_TIMEOUT")),5000);
        leader.once("error",error=>{clearTimeout(timer);reject(error);});
        leader.once("exit",()=>{clearTimeout(timer);reject(new Error("DUMMY_TOPOLOGY_EXIT"));});
        leader.on("message",(message:unknown)=>{
          const m=message as Partial<Ready>;
          if(m?.type==="ready" && Number.isSafeInteger(m.watchdog) && Number.isSafeInteger(m.child) && Number.isSafeInteger(m.reaper) && (m.watchdog??0)>1 && (m.reaper??0)>1 && (m.child??0)>1) {
            clearTimeout(timer);resolve(m as Ready);
          }
        });
      });
      return new DummyTopology(leader,ready);
    } catch(error) { leader.kill("SIGTERM"); await exited(leader); throw error; }
  }
  static async simulateStartupAbort():Promise<Ready & {leader:number}> {
    const leader=spawn(process.execPath,[fileURLToPath(import.meta.url),"--leader","--abort-before-ready"],
      {detached:true,stdio:["ignore","ignore","ignore","ipc"]});
    try {
      const started=await new Promise<Ready>((resolve,reject)=>{
        const timer=setTimeout(()=>reject(new Error("DUMMY_STARTUP_TIMEOUT")),5000);
        leader.once("error",error=>{clearTimeout(timer);reject(error);});
        leader.once("exit",()=>{clearTimeout(timer);reject(new Error("DUMMY_STARTUP_EARLY_EXIT"));});
        leader.on("message",(value:unknown)=>{
          const m=value as Partial<Ready>;
          if(m?.type==="ready" && m.watchdog && m.reaper && m.child) {clearTimeout(timer);resolve(m as Ready);}
        });
      });
      const pid=leader.pid!;
      await exited(leader);
      return {...started,leader:pid};
    } catch(error) { leader.kill("SIGTERM"); await exited(leader); throw error; }
  }
  get leaderPid():number { return this.#leader.pid!; }
  async stop():Promise<void> { if(this.#leader.connected)this.#leader.send({type:"stop"}); await this.#exit; }
  async crashLeader():Promise<void> { this.#leader.kill("SIGKILL"); await this.#exit; }
  async crashWatchdog():Promise<void> { if(this.#leader.connected)this.#leader.send({type:"crash-watchdog"}); await this.#exit; }
  async crashReaper():Promise<void> { if(this.#leader.connected)this.#leader.send({type:"crash-reaper"}); await this.#exit; }
  async crashBoth():Promise<void> { if(this.#leader.connected)this.#leader.send({type:"crash-both"}); await this.#exit; }
}
async function leaderMain():Promise<void> {
  if(!process.connected || !process.send || !ownGroup()) return;
  const watchdog=spawn(process.execPath,[fileURLToPath(import.meta.url),"--watchdog"],
    {stdio:["ignore","ignore","ignore","ipc"]});
  let stopped=false;
  const stop=()=>{ if(stopped)return; stopped=true; ownGroupExit(); };
  process.once("disconnect",stop);
  process.once("SIGTERM",stop);
  watchdog.once("error",stop);
  watchdog.once("exit",stop);
  process.on("message",(message:unknown)=>{
    switch((message as {type?:string})?.type) {
      case "stop": stop(); break;
      case "crash-watchdog": watchdog.kill("SIGKILL"); break;
      case "crash-both": watchdog.kill("SIGKILL"); process.kill(process.pid,"SIGKILL"); break;
      case "crash-reaper": if(watchdog.connected)watchdog.send({type:"crash-reaper"}); break;
    }
  });
  watchdog.on("message",(message:unknown)=>{
    const m=message as {type?:string;reaper?:number;child?:number};
    if(m?.type==="ready" && watchdog.pid && m.reaper && m.child) {
      if ([watchdog.pid,m.reaper,m.child].some(pid=>groupOf(pid)!==process.pid)) stop();
      process.send?.({type:"ready",watchdog:watchdog.pid,reaper:m.reaper,child:m.child});
      if(process.argv[3]==="--abort-before-ready") stop();
    }
  });
}
async function watchdogMain():Promise<void> {
  if(!process.connected || !process.send) return;
  const reaper=spawn(process.execPath,[fileURLToPath(import.meta.url),"--reaper"],
    {stdio:["ignore","ignore","ignore","ipc"]});
  const stop=()=>reaper.kill("SIGTERM");
  process.once("disconnect",stop);
  process.once("SIGTERM",stop);
  process.on("message",(message:unknown)=>{if((message as {type?:string})?.type==="crash-reaper")reaper.kill("SIGKILL");});
  reaper.on("message",(message:unknown)=>{
    const m=message as {type?:string;child?:number};
    if(m?.type==="ready" && reaper.pid && m.child) process.send?.({type:"ready",reaper:reaper.pid,child:m.child});
  });
  await exited(reaper);
  if(process.connected)process.disconnect?.();
}
async function reaperMain():Promise<void> {
  if(!process.connected || !process.send) return;
  // Deliberately non-cooperative: this process does not observe IPC or parent state.
  const child=spawn(process.execPath,["-e","setInterval(()=>{},1000)"],{stdio:"ignore"});
  const stop=()=>child.kill("SIGTERM");
  process.once("disconnect",stop);
  process.once("SIGTERM",stop);
  if(!child.pid) { stop(); return; }
  process.send({type:"ready",child:child.pid});
  await exited(child);
  if(process.connected)process.disconnect?.();
}
if(process.argv[2]==="--leader") void leaderMain().catch(()=>{process.exitCode=1;});
if(process.argv[2]==="--watchdog") void watchdogMain().catch(()=>{process.exitCode=1;});
if(process.argv[2]==="--reaper") void reaperMain().catch(()=>{process.exitCode=1;});
