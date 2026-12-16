# ส่งต่องาน Foundation

## P00-WIP

ฐาน Git คือ commit เต็มใน [queue.json](../queue.json) หลังรวม PR 1 ตรวจประวัติย้อนหลังเท่านั้นด้วย `bun scripts/testing/rust-migration-work.ts status --json` และ `bun scripts/testing/rust-migration-work.ts validate` งานใหม่ใช้ Foundation queue เท่านั้น บนฐานนี้ ทะเบียน revision 52054 มีผู้ประสานงานเดิม muse-lead รุ่น 367 ไม่มีงานที่ถือสิทธิ์อยู่ การจอง external-wip-2026-11-10 ถูกปล่อยแล้ว สิทธิ์หมดอายุไม่ได้โอนงานให้ใคร ห้ามยึดคิวหรือเขียนทับหลักฐานเดิม

| ขอบเขต | ผู้ดูแลและสิ่งที่ต้องรักษา |
| --- | --- |
| Git, root Cargo, lockfile, CI, สัญญากลางและทะเบียน | Codex ตรวจผลและรวมงานทีละชุด เมื่อเปลี่ยนสัญญาต้องตรวจผู้ใช้ N และ N−1 |
| application, domain และ adapter | เจ้าของตาม [ตาราง crate](crates.csv) แยกสิทธิ์เขียนต่อไฟล์และฐานข้อมูลทดสอบ |
| Talent กับ Files | ห้ามตัดการตรวจสิทธิ์และ lease ระหว่างอ่านไฟล์แนบจนผู้เรียกทุกจุดเปลี่ยนพร้อมผลทดสอบ |
| Identity Access กับ POS | ห้ามขยายขอบเขตผู้ใช้เมื่อเปลี่ยน read plan ให้ตรวจบริษัท สาขา และผู้รับมอบหมาย |
| งานเดิมที่มีข้อยกเว้น | [บัญชีงาน](migration.csv) มี 156 งาน blocked ในระดับ task และ 153 packet ที่ blocked ห้ามบวกสองจำนวนนี้ ยังมีสองงาน retirement และ integration.final ที่ pending ทบทวนภายใน 2026-12-23 ไม่รวมการตรวจรับ production |
| ระบบที่เปิดใช้งาน | รักษา dev 3100, production ส่วนตัว 3101 และ PostgreSQL 5432 ห้ามแก้ staging หรือรัน full acceptance |

## P01-QUEUE

Git เป็นแหล่งตัดสินสถานะ Codex อ่าน HEAD ล่าสุดและตรวจ diff ก่อนจอง ระบุ worker และ resources เป็นชื่อพาธโฟลเดอร์หรือชื่อทรัพยากรตรงกันทุกเครื่อง ใช้ชื่อมาตรฐานตัวเล็ก เช่น `modules/pos` และ `db/pos-fixture` ห้ามใช้ชื่อแทน ถือสิทธิ์เมื่อ commit จองไปถึง branch กลางแบบ fast-forward แล้วเท่านั้น ถ้าสองเครื่องเริ่มจากฐานเดียวกัน เครื่องที่ push ไม่ผ่านต้องหยุด fetch และตรวจรายการใหม่ ห้าม force push การตรวจในเครื่องอย่างเดียวล็อกอีกเครื่องไม่ได้

1. เปลี่ยน planned เป็น in_progress พร้อม worker และ resources สั่ง Muse ด้วยรหัสงาน SHA ขอบเขตเขียนและรายการตรวจ
2. ส่งกลับรหัสงาน SHA ไฟล์ที่แก้ ผลตรวจจริง ผู้เรียกที่ยังเหลือ ข้อจำกัด และคำสั่งถัดไป เก็บ log ชั่วคราวใน .scratch/dev เท่านั้น
3. หยุดผู้เขียนก่อนส่ง review หรือ blocked ใส่ evidence เป็นพาธสัมพัทธ์จาก Foundation รอ Codex ตรวจผลและเปลี่ยนเป็น done เฉพาะเมื่อครบเกณฑ์ งาน waived ต้องระบุผู้อนุมัติและข้อจำกัด ห้ามผู้ทำตรวจรับเอง
4. รัน `python3 scripts/docs/foundation-progress.py --write` แล้วรันอีกครั้งโดยไม่ใส่ --write การซ้อมในหน่วยความจำปฏิเสธรหัสซ้ำและการจอง modules/pos/server ทับ modules/pos แล้วรับการส่งต่อหลัง A หยุดเขียนและส่งหลักฐานให้ B
5. commit JSON และ Markdown พร้อมกัน ตรวจ SHA บน remote อีกครั้ง ส่งไป GitHub Projects เฉพาะคอลัมน์ใน [community.csv](../community.csv) โดยใช้ Phase เป็นกุญแจอัปเดตแถวเดิม ตรวจยอดทุกคอลัมน์หลัง sync หากบอร์ดเสียให้สร้างใหม่จาก Git ห้ามย้อนสถานะ Git ตามบอร์ด ห้ามส่งชื่อเครื่อง ชื่อผู้ใช้ พาธ ลูกค้า ข้อมูลสิทธิ์ หรือรายละเอียด Enterprise

ตัวอย่างส่งต่อจาก P01-OWN ให้ P02-APP ใช้ `python3 scripts/docs/foundation-crates.py --check` ตรวจขอบเขต 42 crate และตรวจกรณีจำลองการดึง SQLx/Axum ผ่าน dependency ขณะนี้ยังไม่มี Rust UI ให้รับรอง อ่าน [manifest](../contracts/app.md) ก่อนวาง loader ใน P03

## อ่านหลักฐาน migration ต่อจาก Foundation

ใช้ task เป็นกุญแจค้นใน `executionPlan.tasks` ของ [ทะเบียนเดิม](../../rust-delivery-bundles.json) อ่านทั้ง handoff, checks, retainedLegacy และ nextAction ข้อความสั้นอาจตัดกลางประโยค ตารางนี้คงสถานะ ณ ฐานเดิมไว้เพื่อให้ตรวจย้อนหลังได้

- `impl.r15w22.staff` ส่งงานให้ Work Projection แล้ว ตรวจ commit `44f5bdfa0a` และไฟล์ native_r3_staff ใน adapters กับ domain ก่อนปิดรายการซ้ำ
- `mount.platform.page_layouts_account` มีงานแทนใน PDA ที่ `aa8efb812b` ต้องยืนยันการตั้งค่า origin กับคำขอจริงอีกครั้ง
- `zverify.recovery-noop-sql-20261116` มีสถานะต่างจากงานต้นฉบับ ตรวจใบรับงานก่อนเปลี่ยนสถานะ ไม่ใช้เลข commit ที่ซ้ำกับงาน staff เป็นหลักฐานเพียงอย่างเดียว
- `retire.talent.standing-delegation-residue` ที่ `819dec3657` ตัดตัวอ่านที่ไม่มีผู้ใช้และเพิ่ม Rust lease พร้อมการทดสอบพอร์ตจำลอง 19 กรณี ต้องผูกกับ transaction เดียวของ Files ตรวจซ้ำทั้งสิทธิ์ ผู้ใช้ ภาพข้อมูล และหลักฐานการปฏิเสธ ตรวจ rollback และห้ามปล่อย bytes ก่อน commit ผู้ใช้เดิมอยู่ที่ `modules/files/server/src/adapters/attachments/service.ts`
- `retire.technology.next-read-family-20` ที่ commit เดียวกันตัด export ที่ไม่มีผู้เรียกและชี้ไปไฟล์ที่ไม่มีแล้ว ตรวจ `record-source-authority.ts` ซึ่งยังต้องใช้ iam-probe-sql ห้ามถอนจนกว่าจะย้ายผู้เรียกและทดสอบการเปลี่ยนสิทธิ์กลางคำขอ
- `integration.final` ยังเปิดอยู่ ต้องตรวจรายการข้างต้นพร้อมข้อยกเว้นแยกตามเจ้าของ ไม่ถือว่า merge หรือการผ่าน Cargo เป็นหลักฐานปิดงาน
