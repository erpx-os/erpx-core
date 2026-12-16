import { z } from 'zod';
import { sourceRecordKind } from '@erpx/platform-shared-server/index';
import type { AuthorizedSourceRecord } from '@erpx/records-server/public/source-record-contract';
export type Row = Record<string, string | number | boolean | null>;
export const sourceType = sourceRecordKind, reason = z.string().trim().min(3).max(3000), version = z.number().int().positive();
export type Source = AuthorizedSourceRecord & {
    type: z.infer<typeof sourceType>;
    id: string;
    version: number;
    title: string;
    companyId: string;
    branchId: string | null;
    departmentId: string | null;
    href: string;
};
export type Card = Row & {
    id: string;
    version: number;
    status: string;
    owner_id: string;
    created_by: string;
    updated_at: number;
    due_at: number;
    owner_eligible: number;
};
