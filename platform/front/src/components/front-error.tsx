"use client";
import { useMainLandmark } from "@erpx/platform-ui/components/main";
import { Button } from "@erpx/platform-ui/components/button";
import { buttonVariants } from "@erpx/platform-ui/components/button-variants";

import styles from "@erpx/platform-workplace/routes/front-access/front-access.module.css";
import Link from "next/link";

export function FrontError({
  kind,
  reference,
  retry,
}: {
  kind: "not-found" | "unavailable";
  reference?: string;
  retry?: () => void;
}) {
  const Surface = useMainLandmark() ? "section" : "main";
  return (
    <Surface className={styles.page}>
      <div className={`${styles.wrap} ${styles.errorWrap}`}>
        <section className={styles.card} role="alert" aria-labelledby="front-error-title">
          <h1 className={styles.title} id="front-error-title">
            {kind === "not-found" ? "ไม่พบจุดงานนี้" : "เปิดหน้างานไม่ได้ในขณะนี้"}
          </h1>
          <p className={styles.lead}>
            {kind === "not-found"
              ? "ตรวจสอบลิงก์หรือเลือกบริษัทและจุดงานใหม่ หากเคยใช้งานได้ กรุณาแจ้งผู้ดูแลบริษัทเพื่อตรวจสิทธิ์"
              : "ลองโหลดอีกครั้ง หากยังมีปัญหา กรุณาแจ้งผู้ดูแลพร้อมรหัสอ้างอิง"}
          </p>
          <div className={styles.errorActions}>
            {retry && <Button onClick={retry}>ลองอีกครั้ง</Button>}
            <Link className={buttonVariants({ variant: retry ? "secondary" : "primary" })} href="/">
              เลือกจุดงาน
            </Link>
          </div>
          {reference && <p className={styles.errorReference}>รหัสอ้างอิง: {reference}</p>}
        </section>
      </div>
    </Surface>
  );
}
