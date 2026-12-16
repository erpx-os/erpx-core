/** Type-only compatibility surface. The TypeScript timeline read
 * (`customerDirectory`/`customerTimeline` in the retired adapters/timeline
 * transport) was deleted after the native customer-timeline route mount;
 * the native owner serves those reads. Remaining consumers import only
 * these types. */
export type { CustomerActivityItem } from "@erpx/customer-360-server/domain/timeline";
