import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { authorizePosProductImageTarget } from "@erpx/files-server/public/attachments/policy";
import { prepareAttachmentBinding } from "@erpx/files-server/public/attachments/service";
import type { SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { createPosImageSource, type PosImageSourceUnit, type ImageSource } from "@erpx/pos-server/application/pos-image-source";
import { nativePosProductImageSourceStatement } from "./native-pos-core-statement";
import { createHash, randomUUID } from "node:crypto";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
function unit(db: SqlDatabase): PosImageSourceUnit<SqlStatement> {
    return {
        readPosProductImages1: (facts: {
            imageId: string;
            companyId: string;
            fact2: string | null;
            fact3: string | null;
        }) => nativePosProductImageSourceStatement<ImageSource>(db, facts),
        authorizePosProductImageTarget: (arg0: WorkContext, arg1: string, arg2: "read" | "bind") => authorizePosProductImageTarget(db, arg0, arg1, arg2),
        prepareAttachmentBinding: (arg0: WorkContext, arg1: {
            attachmentSetIds: string[];
            bindingContract: {
                targetType: string;
                bindingType: string;
                contexts: {
                    purposeKey: string;
                    componentKind: "record";
                    componentRef: string | null;
                }[];
            };
            targetId: string;
            expectedTargetVersion: number;
            commandId: string;
            bindingId: string;
        }, arg2: {
            compatibilityAdapter: true;
        }) => prepareAttachmentBinding(db, arg0, arg1, arg2), batch: effects => db.batch(effects)
    };
}
const application = createPosImageSource<SqlStatement>({ clock: { now: () => Date.now() }, uuid: randomUUID, hash: value => createHash("sha256").update(value).digest("hex"), environment: key => process.env[key], require: requirePermission, error: (status, code, message) => new ApiError(status, code, message), forActor: async (actor) => unit((await holdingResources(actor.holdingId)).write) });
export function requirePosImageSource(db: SqlDatabase, actor: WorkContext, imageId: string, productId?: string, bindKey?: string) { return application.requirePosImageSource(unit(db), actor, imageId, productId, bindKey); }
