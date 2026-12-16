import {z} from "zod";
import {pageLayoutSchema} from "@erpx/work-projection-ui/lib/page-layouts";
export const pageLayoutInputSchema = z
  .object({
    action: z.enum(["save", "reset", "publish"]),
    expectedVersion: z.number().int().nonnegative(),
    layout: pageLayoutSchema.nullable(),
  })
  .strict();
