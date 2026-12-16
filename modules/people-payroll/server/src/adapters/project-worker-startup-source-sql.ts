import 'server-only';
const projectWorkerCapabilities=['projects.wbs','people.worker-reference'] as const;
export type ProjectWorkerStartupProof={kind:'project-worker-startup'|'learning-worker-startup';companyId:string;accountId:string;personId:string;engagementId:string;commandId:string;operation:'people.directory.create'|'people.directory.update';mode:'create'|'link';resultVersion:number};
export type ProjectWorkerPlacementProof={kind:'project-worker-placement'|'learning-worker-placement';companyId:string;accountId:string;personId:string;engagementId:string;starterCommandId:string;starterRequestHash:string;caseId:string;commandId:string;authorizingAssignmentId:string;definition:Record<string,unknown>;reviewSnapshot:Record<string,unknown>};
/** Two fixed foundation consumers. No public command accepts a capability,
 * source kind, marker or table selector supplied by its caller. Source,
 * placement, marked and terminal reads are owned by the Rust native read
 * registry (`people_payroll_rd_project_worker_*`); this module carries only
 * the fixed consumer metadata. */
export type WorkerStartupConsumer='projects'|'learn';
export function workerStartupSourcePolicy(consumer:WorkerStartupConsumer){
 switch(consumer){
  case 'projects':return {consumer,capabilities:projectWorkerCapabilities,releases:['projects','people_payroll'] as const,starterTable:'people_project_worker_starters',placementTable:'people_project_worker_placements',startupKind:'project-worker-startup',placementKind:'project-worker-placement',startupMarker:'_projectWorkerStartup',placementMarker:'_projectWorkerPlacement',errorPrefix:'PROJECT_WORKER_'} as const;
  case 'learn':return {consumer,capabilities:['learn.assignments','people.learner-reference'] as const,releases:['learning','people_payroll'] as const,starterTable:'people_learning_worker_starters',placementTable:'people_learning_worker_placements',startupKind:'learning-worker-startup',placementKind:'learning-worker-placement',startupMarker:'_learningWorkerStartup',placementMarker:'_learningWorkerPlacement',errorPrefix:'LEARNING_WORKER_'} as const;
  default:throw Error('WORKER_STARTUP_CONSUMER_REQUIRED');
 }
}
