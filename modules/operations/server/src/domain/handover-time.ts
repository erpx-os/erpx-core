import type { WorkItem } from "@erpx/work-projection-ui/lib/work-item";

type HandoverKind = "completed" | "pending" | "blocked";
export type HandoverItem = Pick<WorkItem,"id"|"title"|"status"|"updatedAt"|"href"|"nextAction"|"blocker"> & {
  kind:HandoverKind;sourceVersion:number;planned:boolean;sourceKind?:"staff_task"|"pms_record";
};
export function bangkokToday(now:number) {
  return new Date(now+7*60*60_000).toISOString().slice(0,10);
}
export function handoverKind(item:Pick<WorkItem,"queue"|"status"|"blocker">):HandoverKind {
  return item.blocker?.trim()?"blocked":item.queue==="completed"&&item.status==="completed"?"completed":"pending";
}

