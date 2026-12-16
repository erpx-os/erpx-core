import { GuestBookingManagementWorkspace } from "@erpx/pms-ui/components/guest-booking-management-workspace";
import { BookingCopy } from "@erpx/pms-ui/components/booking-copy";
import { notFound } from "next/navigation";
import styles from "@erpx/pms-ui/components/booking.module.css";
export const dynamic = "force-dynamic";
export default async function ManageBooking({
  params,
}: {
  params: Promise<{ holdingSlug: string }>;
}) {
  // Same pilot gate as the sibling booking pages and this surface's API
  // (404 BOOKING_COMING_SOON): never render a workspace that cannot call it.
  if (process.env.PMS_STRIPE_BOOKING_ENABLED === "false") notFound();
  const { holdingSlug } = await params;
  return (
    <main className={styles.wrap}>
      <header className={styles.hero}>
        <BookingCopy className={styles.eyebrow}>Your stay</BookingCopy>
        <BookingCopy as="h1">Manage your booking.</BookingCopy>
        <BookingCopy as="p">
          Review your reservation, change dates and rooms, or cancel selected rooms within the accepted policy. Track payments and refunds here.
        </BookingCopy>
      </header>
      <GuestBookingManagementWorkspace slug={holdingSlug} />
    </main>
  );
}
