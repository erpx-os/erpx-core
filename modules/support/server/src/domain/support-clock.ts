import {z} from "zod";
import {businessCalendarSchema} from "@erpx/platform-shared-ui/lib/business-time";
const supportSlaPolicySchema=z.object({calendar:businessCalendarSchema,targetMinutes:z.number().int().min(1).max(28800),pauseWhileWaiting:z.boolean()});
type SupportSlaPolicy=z.infer<typeof supportSlaPolicySchema>;
export type SupportClock={snapshot:SupportSlaPolicy;remainingMs:number;startedAt:number|null;dueAt:number|null;state:'running'|'paused'|'stopped';breachedAt:number|null};
