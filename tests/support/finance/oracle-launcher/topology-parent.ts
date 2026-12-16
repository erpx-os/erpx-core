/** Test-only topology parent. No database or user-selected process. */
import {DummyTopology} from "./topology-prototype";
const topology = await DummyTopology.start();
process.stdout.write(`${JSON.stringify({leader:topology.leaderPid,watchdog:topology.watchdogPid,reaper:topology.reaperPid,child:topology.childPid})}\n`);
setInterval(() => {},1000);
