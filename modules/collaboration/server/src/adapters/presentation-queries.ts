import "server-only";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { createHandbookService } from "@erpx/collaboration-server/application/handbook";
import { nativeHandbookReads } from "@erpx/collaboration-ui/lib/native-handbook-page";

type HandbookReads = ReturnType<typeof createHandbookService>;
type HandbookBound<K extends keyof HandbookReads> = (
  db: SqlDatabase,
  ...args: Parameters<HandbookReads[K]>
) => ReturnType<HandbookReads[K]>;

const handbookAccess: HandbookBound<'handbookAccess'> = async (_db, actor) =>
  (await nativeHandbookReads(actor, actor.holdingSlug)).handbookAccess(actor);

const handbookEditorOptions: HandbookBound<'handbookEditorOptions'> = async (
  _db,
  actor,
) => (await nativeHandbookReads(actor, actor.holdingSlug)).handbookEditorOptions(actor);

const handbookList: HandbookBound<'handbookList'> = async (
  _db,
  actor,
  query,
  editing,
  cursor,
) => {
  const read = await (
    await nativeHandbookReads(actor, actor.holdingSlug)
  ).handbookList(actor, query, editing, cursor);
  return { ...read, items: read.articles };
};

const handbookArticle: HandbookBound<'handbookArticle'> = async (
  _db,
  actor,
  id,
  editing,
  revision,
) =>
  (await nativeHandbookReads(actor, actor.holdingSlug)).handbookArticle(
    actor,
    id,
    editing,
    revision,
  );
import { nativeInboxSummarySSR } from "@erpx/collaboration-server/public/native-inbox-page";
import { nativeMessagingWorkspaceSSR } from '@erpx/collaboration-server/public/native-messaging-page';
import {createHash} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';

type ReadArguments<F extends (...args: never[]) => unknown> = Parameters<F> extends [unknown, ...infer Rest] ? Rest : never;

/** Native composition for presentation readers; the supplied Holding connection stays private. */
export async function collaborationPresentationQueries(holdingId: string) {
  const { write } = await holdingResources(holdingId);
  return {
    handbookList: (...args: ReadArguments<typeof handbookList>) => handbookList(write, ...args),
    handbookEditorOptions: (...args: ReadArguments<typeof handbookEditorOptions>) => handbookEditorOptions(write, ...args),
    handbookAccess: (...args: ReadArguments<typeof handbookAccess>) => handbookAccess(write, ...args),
    handbookArticle: (...args: ReadArguments<typeof handbookArticle>) => handbookArticle(write, ...args),
    /** Native-only owner summary: the TS inbox summary aggregation is deleted;
     * missing native transport fails closed (503) in the owner client. */
    inboxSummary: async (actor: WorkContext) => nativeInboxSummarySSR(actor),
    messagingWorkspace:async(actor:WorkContext,roomId?:string)=>{
      const { overview, history } = await nativeMessagingWorkspaceSSR(actor, roomId);
      const context=createHash('sha256').update(JSON.stringify([actor.userId,actor.companyId,actor.branchId,actor.departmentId,actor.assignmentId,actor.role,actor.authority??null,actor.iam??null])).digest('hex');
      return {overview,history,context};
    },
  };
}
