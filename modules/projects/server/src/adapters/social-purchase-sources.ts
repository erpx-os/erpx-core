import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeProjectLock} from './native-projects-read';
/** r19 retained lock-bearing remainder: the five read fragments below
 * (members image, project/task purchase sources, source-viewer policy,
 * attachment source) are members-share sources, textually lock-free but
 * semantically lock-gated. Consumers must first take
 * projectSocialSourceReadLocks (or the attachment variant), which emit the
 * native staff_projects/staff_project_members table locks in SHARE MODE
 * (SHARE ROW EXCLUSIVE MODE for attachment audits). Do not move these
 * fragments into the lock-free read-head contract or relax either lock
 * mode without explicit instruction. */
export async function projectSocialSourceReadLocks(database:SqlDatabase){return nativeProjectLock('projects_lock_project_members_share',[],database);}


/** Private-file access audits can have deferred owner effects. */
export async function projectSocialAttachmentSourceReadLocks(database:SqlDatabase){return nativeProjectLock('projects_lock_project_members_share_exclusive',[],database);}
