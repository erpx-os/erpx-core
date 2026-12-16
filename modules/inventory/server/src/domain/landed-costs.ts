import {z} from 'zod';
export type LandedCostRow=Record<string,string|number|null>;
export const landedCostCreateSchema=z.object({fulfillmentId:z.string().min(1),costDate:z.iso.date(),description:z.string().trim().min(5).max(500),allocationMethod:z.enum(['quantity','receipt_value']),amount:z.string().regex(/^\d{1,12}(\.\d{1,2})?$/),creditAccountId:z.string().min(1)});
export const landedCostActionSchema=z.object({expectedVersion:z.number().int().positive(),reason:z.string().trim().min(3).max(1000)});
