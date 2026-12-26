export type {HandbookRevision} from "@erpx/collaboration-server/domain/handbook";
import type { createHandbookService } from "../application/handbook";
export type HandbookEditorOptions = Awaited<ReturnType<ReturnType<typeof createHandbookService>["handbookEditorOptions"]>>;
export { createHandbookService } from "../application/handbook";
