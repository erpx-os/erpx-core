/**
 * TEST ORACLE — lane 314 de-exported `serviceTeamSchema` from the TS support
 * public barrel (domain definition retained intra-file). Integration fixtures
 * only need `.parse(...)` validation of literal inputs; this copy is the
 * domain schema verbatim.
 */
import { z } from "zod";
import { serviceCategories } from "@erpx/people-payroll-ui/lib/employee-services";

const category = z.enum(serviceCategories.map(([id]) => id));

export const serviceTeamSchema = z.object({
    name: z.string().trim().min(2).max(160),
    active: z.boolean().default(true),
    expectedVersion: z.number().int().positive().default(1),
    members: z
        .array(z.object({
        userId: z.string().min(1).max(160),
        responsibility: z.enum(["lead", "member"]),
    }))
        .max(100),
    coverage: z
        .array(z.object({
        category,
        scopeKind: z.enum(["holding", "branch", "department"]),
        scopeNodeId: z.string().min(1).max(160),
    }))
        .min(1)
        .max(50),
});
