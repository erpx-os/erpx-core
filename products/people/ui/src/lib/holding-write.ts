import { holdingResources } from "@erpx/platform-runtime-server/public/runtime";

export async function holdingWrite(holdingId: string) {
  return (await holdingResources(holdingId)).write;
}
