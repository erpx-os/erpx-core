import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { WorkItem } from "@erpx/work-projection-ui/lib/work-item";

/** Type-only compatibility for downstream `typeof` projections; no runtime
 * TypeScript reader remains. The native `benefit_work` use case owns the
 * work-queue read, mounted through composition into the native work
 * snapshot `benefitWork` source over the mounted workspace GET route. */
export declare const benefitWork: (actor: WorkContext) => Promise<WorkItem[]>;
