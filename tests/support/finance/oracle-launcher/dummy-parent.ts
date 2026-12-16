/** Test-only parent; no user-supplied commands, ports, or databases. */
import {DummySupervisor} from "./dummy-supervisor";
const supervisor = await DummySupervisor.start();
process.stdout.write(`${JSON.stringify({supervisor:supervisor.supervisorPid,child:supervisor.childPid})}\n`);
setInterval(() => {},1000);
