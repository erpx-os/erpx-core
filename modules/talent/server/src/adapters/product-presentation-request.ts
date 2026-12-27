import "server-only";
import {productHostForHost} from "@erpx/platform-runtime-ui/lib/product-hosts";
import type {TalentProductPresentationOptions,TalentProductSourceTarget} from "@erpx/talent-server/domain/product-entry";
/** Configured product origins tighten the existing source reader, never grant authority. */
export async function talentProductPresentationOptions(kind:TalentProductSourceTarget["kind"],incoming:Pick<Headers,"get">):Promise<TalentProductPresentationOptions>{
 const product=productHostForHost(incoming.get("host"));return product===(kind==="hire"?"people":"recruit")?{strictProduct:true}:{};
}
