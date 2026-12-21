import {z} from "zod";
const text=z.string().trim().min(3).max(2000),version=z.number().int().positive(),id=z.string().min(1);
export const crmActivityChangeSchema=z.discriminatedUnion('action',[
 z.object({action:z.literal('reassign'),expectedVersion:version,ownerId:id,dueDate:z.iso.date(),reason:text}),
 z.object({action:z.enum(['complete','cancel']),expectedVersion:version,reason:text}),
]);
