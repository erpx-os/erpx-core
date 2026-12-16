import 'server-only';
import {createHash} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';

/** Pure presentation cache key; retained for the native handbook screens. */
export function handbookPresentationContext(actor:WorkContext){return createHash('sha256').update(JSON.stringify([actor.userId,actor.assignmentId,actor.role,actor.companyId,actor.branchId,actor.departmentId,actor.authority,actor.iam])).digest('hex');}
