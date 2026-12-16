import "server-only";
import { resourceSlots } from "@erpx/platform-runtime-ui/lib/holding-registry";
import { activeHoldingBindings, runtimeEnv } from "../../../../../platform/runtime/server/src/public/runtime";
import { nativePublicCatalogCommand } from "@erpx/pms-server/public/pms-booking";
import type { BookingCatalogHotel } from "@erpx/pms-server/domain/pms";

/** Published guest content only. Internal/beta workspaces never join this index. */
export async function publicBookingDirectory() {
  if (process.env.PMS_STRIPE_BOOKING_ENABLED === "false") return [];
  const [env, bindings] = await Promise.all([runtimeEnv(), activeHoldingBindings()]);
  const publicHoldings = new Set(resourceSlots(env).filter(slot => !slot.internal && !slot.beta).map(slot => slot.id));
  const groups = await Promise.all(bindings.filter(binding => publicHoldings.has(binding.id)).map(async binding => {
    const hotels = (await nativePublicCatalogCommand(new Headers(), binding.slug)) as unknown as BookingCatalogHotel[];
    return hotels.map(hotel => ({
      slug: binding.slug, id: hotel.id, name: hotel.name,
      description: hotel.description, address: hotel.address, images: hotel.images,
    }));
  }));
  return groups.flat().sort((left, right) => left.name.localeCompare(right.name) || left.slug.localeCompare(right.slug) || left.id.localeCompare(right.id));
}
