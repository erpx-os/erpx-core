/** Prototype supervisor for ownership/lifecycle tests only. It cannot launch
 * PostgreSQL or any caller-supplied executable. No production launcher uses it. */
import {spawn, spawnSync, type ChildProcess} from "node:child_process";
import {fileURLToPath} from "node:url";

type Ready = {type:"ready"; childPid:number; childStart:string};
function startTime(pid:number):string | undefined {
  if (!Number.isSafeInteger(pid) || pid < 2) return undefined;
  const result = spawnSync("/bin/ps", ["-p", String(pid), "-o", "lstart="], {encoding:"utf8"});
  const value = result.status === 0 ? result.stdout.trim() : "";
  return value || undefined;
}
function waitExit(child:ChildProcess):Promise<void> {
  return new Promise((done) => {
    if (child.exitCode !== null || child.signalCode !== null) return done();
    child.once("exit", () => done());
  });
}

export class DummySupervisor {
  #supervisor: ChildProcess;
  #ready: Ready;
  #exit: Promise<void>;
  private constructor(supervisor:ChildProcess, ready:Ready) {
    this.#supervisor=supervisor; this.#ready=ready;
    this.#exit=waitExit(supervisor).then(async () => {
      // Never signal a numeric PID that may have been reused. The dummy child
      // exits on parent change; absence of proof becomes an explicit blocker.
      const deadline = Date.now() + 5000;
      while (startTime(ready.childPid) === ready.childStart && Date.now() < deadline)
        await new Promise(resolve => setTimeout(resolve, 25));
      if (startTime(ready.childPid) === ready.childStart) throw new Error("DUMMY_CHILD_OWNERSHIP_UNRESOLVED");
    });
  }
  static async start():Promise<DummySupervisor> {
    const supervisor=spawn(process.execPath,[fileURLToPath(import.meta.url),"--dummy-supervisor"],
      {detached:true,stdio:["ignore","ignore","ignore","ipc"]});
    try {
      const ready=await new Promise<Ready>((resolve,reject) => {
        const timer=setTimeout(() => reject(new Error("DUMMY_SUPERVISOR_TIMEOUT")),5000);
        supervisor.once("error",(error)=>{clearTimeout(timer);reject(error);});
        supervisor.once("exit",()=>{clearTimeout(timer);reject(new Error("DUMMY_SUPERVISOR_EXIT"));});
        supervisor.on("message",(message:unknown)=>{
          const m=message as Partial<Ready>;
          if(m?.type==="ready" && typeof m.childPid==="number" && typeof m.childStart==="string" && startTime(m.childPid)===m.childStart) {
            clearTimeout(timer);resolve(m as Ready);
          }
        });
      });
      return new DummySupervisor(supervisor,ready);
    } catch(error) { supervisor.kill("SIGTERM"); await waitExit(supervisor); throw error; }
  }
  get supervisorPid():number { return this.#supervisor.pid!; }
  get childPid():number { return this.#ready.childPid; }
  async stop():Promise<void> {
    if(this.#supervisor.connected) this.#supervisor.send({type:"shutdown"});
    await this.#exit;
  }
  async wait():Promise<void> { await this.#exit; }
  /** Test-only: use the held child handle, never an unverified numeric PID. */
  async simulateSupervisorCrash():Promise<void> { this.#supervisor.kill("SIGKILL"); await this.#exit; }
}

async function supervisorMain():Promise<void> {
  const child=spawn(process.execPath,["-e","if(!process.connected)process.exit(0);process.once('disconnect',()=>process.exit(0));setInterval(()=>{},1000)"],{stdio:["ignore","ignore","ignore","ipc"]});
  const start=child.pid && startTime(child.pid);
  if(!child.pid || !start || !process.send) { child.kill("SIGTERM"); process.exitCode=1; return; }
  const shutdown=()=>child.kill("SIGTERM");
  process.once("disconnect",shutdown);
  process.once("SIGTERM",shutdown);
  process.on("message",(message:unknown)=>{if((message as {type?:string})?.type==="shutdown")shutdown();});
  process.send({type:"ready",childPid:child.pid,childStart:start});
  await waitExit(child);
  if(process.connected) process.disconnect?.();
}
if(process.argv[2]==="--dummy-supervisor") void supervisorMain().catch(()=>{process.exitCode=1;});
