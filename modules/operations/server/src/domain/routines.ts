import { z } from "zod";
import { type RoutineRule } from "@erpx/work-projection-ui/lib/routine-calendar";
import type { RecordScope } from "@erpx/operations-server/public/staff-policy";
import { taskFieldsSchema } from '@erpx/operations-server/domain/staff-tasks';
export const templateSchema = taskFieldsSchema
    .extend({
    published: z.boolean().default(true),
    expectedVersion: z.number().int().positive().default(1),
})
    .refine((v) => v.startApprovers.length + v.completionApprovers.length > 0, {
    message: "Configure at least one start or completion approver.",
});
export type TemplateRow = RecordScope & {
    id: string;
    title: string;
    description: string;
    creator_user_id: string;
    assignee_user_id: string;
    project_id: string | null;
    start_approvers_json: string;
    completion_approvers_json: string;
    published: number;
    version: number;
    created_at: number;
    updated_at: number;
};
export type ScheduleRow = RoutineRule & {
    id: string;
    template_id: string;
    company_id: string;
    due_offset_hours: number;
    state: "active" | "paused" | "ended";
    next_occurrence_at: number | null;
    paused_at: number | null;
    last_generated_at: number | null;
    last_error: string | null;
    version: number;
    created_at: number;
    updated_at: number;
};

