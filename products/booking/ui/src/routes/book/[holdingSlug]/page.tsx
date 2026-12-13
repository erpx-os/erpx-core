import { nativePublicCatalogCommand, type bookingCatalog } from "@erpx/pms-server/public/pms-booking";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { ActionLink as UiActionLink } from "@erpx/platform-ui/components/foundation";
import { notFound } from "next/navigation";
import Link from "next/link";

import { GuestBookingVisualPrototype } from "@erpx/pms-ui/components/visual-prototype";
import { PublicBookingReservation } from "@erpx/pms-ui/components/public-booking-reservation";
import { BookingGallery } from "@erpx/pms-ui/components/booking-gallery";
import { BookingCopy } from "@erpx/pms-ui/components/booking-copy";
import styles from "@erpx/pms-ui/components/booking.module.css";
export const dynamic = "force-dynamic";
type Hotel = Awaited<ReturnType<typeof bookingCatalog>>[number];
const noCookieHeaders: Pick<Headers, "get"> = { get: () => null };
async function bookingCatalogHotels(holdingSlug: string): Promise<Hotel[]> {
  try {
    return (await nativePublicCatalogCommand(noCookieHeaders, holdingSlug)) as unknown as Hotel[];
  } catch (e) {
    if (e instanceof ApiError && e.code === "NATIVE_PMS_PUBLIC_BOOKING_TARGET_UNAVAILABLE") notFound();
    throw e;
  }
}
export default async function BookingPage({
  params,
  searchParams,
}: {
  params: Promise<{ holdingSlug: string }>;
  searchParams: Promise<{ prototype?: string }>;
}) {
  if (
    process.env.PMS_STRIPE_BOOKING_ENABLED === "false"
  )
    notFound();
  const { holdingSlug } = await params;
  if (process.env.NODE_ENV !== "production" && (await searchParams).prototype === "1") return <GuestBookingVisualPrototype />;
  const hotels = await bookingCatalogHotels(holdingSlug);
  return (
    <main className={styles.wrap}>
      <header className={styles.hero}>
        <BookingCopy className={styles.eyebrow}>A place for your next chapter</BookingCopy>
        <BookingCopy as="h1">Find a stay that feels right.</BookingCopy>
        <BookingCopy as="p">
          Explore our hotels, compare room options and reserve your stay. Book directly and complete
          payment securely online.
        </BookingCopy>
      </header>
      {hotels.length ? (
        <>
          <PublicBookingReservation
            slug={holdingSlug}
            hotels={hotels}
            today={new Intl.DateTimeFormat("en-CA", {
              timeZone: "Asia/Bangkok",
            }).format(new Date())}
          />
          <section className={styles.surface}>
            <BookingCopy as="h2">Our hotels</BookingCopy>
            {hotels.map((h) => (
              <article className={styles.offer} key={h.id}>
                <div>
                  <BookingGallery slug={holdingSlug} compact images={h.images}/>
                  <h3>
                    <Link href={`/book/${holdingSlug}/${h.id}`}>{h.name}</Link>
                  </h3>
                  <p>{h.description}</p>
                  <p>{h.address}</p>
                </div>
                <UiActionLink
                  variant="secondary"
                  className={styles.secondary}
                  href={`/book/${holdingSlug}/${h.id}`}
                >
                  <BookingCopy>View hotel</BookingCopy>
                </UiActionLink>
              </article>
            ))}
          </section>
        </>
      ) : (
        <section className={styles.surface}>
          <BookingCopy as="h2">Online reservations are not open yet</BookingCopy>
          <BookingCopy as="p">Our hotels will appear here when they are ready to accept direct bookings.</BookingCopy>
        </section>
      )}
    </main>
  );
}
