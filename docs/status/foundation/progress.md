# Foundation progress

Generated from [queue.json](queue.json). Done counts reviewed phase deliverables. Waivers remain separate. Public contribution availability requires a separate review.

| Phase | Done | Waived | Blocked | Active | Review | Planned |
| --- | --- | --- | --- | --- | --- | --- |
| M00 | 5/6 | 1 | 0 | 0 | 0 | 0 |
| P00 | 4/4 | 0 | 0 | 0 | 0 | 0 |
| P01 | 6/6 | 0 | 0 | 0 | 0 | 0 |
| P02 | 8/8 | 0 | 0 | 0 | 0 | 0 |
| P03 | 0/5 | 0 | 0 | 0 | 0 | 5 |
| P04 | 0/4 | 0 | 0 | 0 | 0 | 4 |
| P05 | 0/90 | 0 | 0 | 0 | 0 | 90 |
| P06 | 0/5 | 0 | 0 | 0 | 0 | 5 |
| P07 | 0/4 | 0 | 0 | 0 | 0 | 4 |
| P08 | 0/4 | 0 | 0 | 0 | 0 | 4 |

## M00

- [x] M00-HANDOFF · [done](README.md) · รับมอบจากผู้ประสานงาน migration ตรวจหลักฐานจบงาน ผู้ที่ยังเขียนไฟล์ การจองงาน และงานค้าง
- [x] M00-REFS · [done](README.md) · เทียบ branch ในเครื่องกับ remote ระบุ SHA ต้นทางและปลายทางที่ตกลงใช้ ตรวจสิทธิ์และกฎการรวม
- [x] M00-CANDIDATE · [done](README.md) · จำลองผลรวมจาก SHA ที่ตรึงไว้ แจกงานแก้ข้อขัดแย้งตามเจ้าของ และบันทึกผลรวมที่จะตรวจ
- [ ] M00-CHECK · [waived](README.md) · ตรวจผลรวมทั้ง Rust และผู้ใช้ API เดิม ทำซ้ำกรณีเสี่ยง พร้อมเตรียมวิธีย้อนกลับ
- [x] M00-MERGE · [done](README.md) · Codex ทวนฐานอีกครั้ง ตรวจผล CI และการอนุมัติที่ repo กำหนด แล้วจึงรวมเข้า `development` ตามสิทธิ์
- [x] M00-VERIFY · [done](README.md) · เทียบผลที่ remote กับผลที่ตรวจ ทดสอบซ้ำ บันทึก SHA และหลักฐานให้ P00-BASE

## P00

- [x] P00-BASE · [done](README.md) · บันทึก SHA ผลรวม R จาก M00-VERIFY และตรวจย้อนกลับถึงหลักฐานการย้าย Rust
- [x] P00-MAP · [done](trace/README.md) · สำรวจหน้า เส้นทาง API และงานเบื้องหลังจากฐานหลัง merge จับคู่กับเป้าหมายผู้ใช้ของทุกฟีเจอร์และเจ้าของบริการ
- [x] P00-WIP · [done](delivery/handoff.md) · ระบุงานค้าง ทรัพยากรที่มีผู้ใช้ และสัญญาที่ห้ามเปลี่ยนเอง
- [x] P00-RECOVERY · [done](delivery/recovery.md) · กำหนดฐานย้อนกลับและขอบเขตที่ต้องรักษา

## P01

- [x] P01-INDEX · [done](README.md) · จัด README, คู่มือผู้ร่วมพัฒนา และ docs/TOC.md ให้พาไปถึงงานจริง
- [x] P01-OWN · [done](delivery/boundaries.md) · ออกแบบ Cargo workspace เดียวสำหรับ Rust และ Dioxus จัด apps, products, modules และ platform ตาม DDD ระบุผู้เขียนข้อมูล พอร์ตและตัวเชื่อมของแต่ละบริบท พร้อมแผนย้ายและรวม crate
- [x] P01-WORDS · [done](delivery/words.md) · จัดศัพท์ธุรกิจ ขอบเขตเจ้าของข้อมูล และบันทึกเหตุผลการตัดสินใจ
- [x] P01-BRANCH · [done](delivery/branches.md) · กำหนดฐาน Foundation และวิธีรวมงานรายแอป
- [x] P01-OPEN · [done](delivery/community.md) · แยกขอบเขต Community และ Enterprise วาง Roadmap สาธารณะของ Community ทุกระยะ และกำหนดสิ่งที่ต้องตรวจสิทธิ์ก่อนเผยแพร่
- [x] P01-QUEUE · [done](delivery/handoff.md) · วางทะเบียน JSON ใน Git และกำหนดใน `AGENTS.md` ให้ Muse CLI ใช้โค้ดเดิม ลดส่วนซ้ำ งดคอมเมนต์ในซอร์สและเทสต์ และส่งผลย่อให้ Codex จัดการคิวพร้อมซิงก์ Markdown กับ GitHub Projects

## P02

- [x] P02-APP · [done](contracts/app.md) · กำหนด manifest ของแอป วิธีติดตั้ง การเปิดใน Shell และการถอดออก
- [x] P02-AUTH · [done](contracts/access.md) · ทำตารางสิทธิ์บุคคล บริษัท สาขา บทบาท และหน้าต่าง แยกอำนาจรายแอป โมดูล และ Field
- [x] P02-DATA · [done](contracts/data.md) · แยกสิทธิ์ส่ง เก็บ เลิกแชร์ และนำข้อมูลไปใช้ต่อ พร้อมข้อยกเว้นราย Field เมื่อแยกสาขา
- [x] P02-TX · [done](contracts/transactions.md) · ระบุเจ้าของผลธุรกรรมและสัญญาตรวจอัตโนมัติด้วยรหัสเดิม รวมเงื่อนไขส่งเข้า Inbox แยก Command และ Query ตาม CQRS ทดสอบการอ่านสถานะซ้ำโดยไม่ก่อธุรกรรมใหม่
- [x] P02-UI · [done](contracts/ui.md) · จัดตัวอย่างมาตรฐาน Horizon + Pulse ระดับ Stunning สำหรับ Core และทุกบริการ ออกแบบ Dioxus จากงานของผู้ใช้ เลือกวิธีจัดหน้าตามพื้นที่และอุปกรณ์
- [x] P02-AI · [done](contracts/extensions.md) · กำหนดขอบเขตเมนูเพิ่ม สิทธิ์และการคิดค่าใช้จ่าย
- [x] P02-OPS · [done](contracts/operations.md) · ออกแบบฐาน Dev Container ร่วมขนาดเล็ก แยกเครื่องมือเสริม ระบุวิธีวัดขนาดและแคช พร้อมแผน macOS, LAN และการอัปเกรด
- [x] P02-TEST · [done](contracts/testing.md) · เชื่อมจุดประสงค์ สิทธิ์ และผลทางธุรกิจของทุกฟีเจอร์กับกรณีทดสอบ วัดความง่ายของขั้นตอนใหม่และตรวจคุณภาพภาพกับการเคลื่อนไหว

## P03

- [ ] P03-CUT · planned · ตั้งฐาน Rust และ Dioxus จาก commit ที่ยืนยันไว้ ย้ายทางเข้า HTTP และ SSO
- [ ] P03-DEV · planned · ทดสอบ Dev Container จาก fork บน macOS, Linux และ WSL 2 พร้อมวัดการใช้แคชซ้ำ เทียบขนาดอิมเมจ ยอดดาวน์โหลด และพื้นที่ใช้งานจริงของแต่ละชุดบน ARM64 และ AMD64
- [ ] P03-RENDER · planned · ทดสอบหน้าตัวอย่างที่อ่านและบันทึกข้อมูลจำลองผ่าน Rust
- [ ] P03-CAT · planned · พิสูจน์การเพิ่มผลิตภัณฑ์ที่ไม่อยู่ในชุด build ของ Core
- [ ] P03-QUALITY · planned · ตรวจคุณภาพโค้ด การใช้ Rust ร่วมกัน การไม่เพิ่มคอมเมนต์ ผลทดสอบผู้เรียก สัญญา เอกสาร และการซิงก์ Markdown กับ GitHub Projects ตรวจทิศทาง dependency การสลับ adapter และผลต่างของจำนวนจุดที่ต้องดูแล

## P04

- [ ] P04-LOGIN · planned · ตั้งผู้ดูแลเครื่องแรกและทดสอบบัญชีสาขากับบัญชีองค์กร
- [ ] P04-SHELL · planned · เปิด Tiles + Inbox หน้าเริ่มตามบทบาทและลิงก์ตรง
- [ ] P04-LOCAL · planned · ทดสอบ macOS แบบ Local, Server และการแชร์ LAN ฟรี
- [ ] P04-READY · planned · รับรองฐานร่วมให้ทีมรายแอป

## P05

- [ ] P05-APPS-01 · planned · กำหนดขอบเขต
- [ ] P05-APPS-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-APPS-03 · planned · เปิดใน ERPX
- [ ] P05-APPS-04 · planned · ตรวจความถูกต้อง
- [ ] P05-APPS-05 · planned · ส่งตรวจรุ่น
- [ ] P05-POS-01 · planned · กำหนดขอบเขต
- [ ] P05-POS-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-POS-03 · planned · เปิดใน ERPX
- [ ] P05-POS-04 · planned · ตรวจความถูกต้อง
- [ ] P05-POS-05 · planned · ส่งตรวจรุ่น
- [ ] P05-PMS-01 · planned · กำหนดขอบเขต
- [ ] P05-PMS-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-PMS-03 · planned · เปิดใน ERPX
- [ ] P05-PMS-04 · planned · ตรวจความถูกต้อง
- [ ] P05-PMS-05 · planned · ส่งตรวจรุ่น
- [ ] P05-FINANCE-01 · planned · กำหนดขอบเขต
- [ ] P05-FINANCE-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-FINANCE-03 · planned · เปิดใน ERPX
- [ ] P05-FINANCE-04 · planned · ตรวจความถูกต้อง
- [ ] P05-FINANCE-05 · planned · ส่งตรวจรุ่น
- [ ] P05-PEOPLE-01 · planned · กำหนดขอบเขต
- [ ] P05-PEOPLE-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-PEOPLE-03 · planned · เปิดใน ERPX
- [ ] P05-PEOPLE-04 · planned · ตรวจความถูกต้อง
- [ ] P05-PEOPLE-05 · planned · ส่งตรวจรุ่น
- [ ] P05-SALES-01 · planned · กำหนดขอบเขต
- [ ] P05-SALES-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-SALES-03 · planned · เปิดใน ERPX
- [ ] P05-SALES-04 · planned · ตรวจความถูกต้อง
- [ ] P05-SALES-05 · planned · ส่งตรวจรุ่น
- [ ] P05-SUPPLY-01 · planned · กำหนดขอบเขต
- [ ] P05-SUPPLY-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-SUPPLY-03 · planned · เปิดใน ERPX
- [ ] P05-SUPPLY-04 · planned · ตรวจความถูกต้อง
- [ ] P05-SUPPLY-05 · planned · ส่งตรวจรุ่น
- [ ] P05-ASSETS-01 · planned · กำหนดขอบเขต
- [ ] P05-ASSETS-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-ASSETS-03 · planned · เปิดใน ERPX
- [ ] P05-ASSETS-04 · planned · ตรวจความถูกต้อง
- [ ] P05-ASSETS-05 · planned · ส่งตรวจรุ่น
- [ ] P05-PROJECTS-01 · planned · กำหนดขอบเขต
- [ ] P05-PROJECTS-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-PROJECTS-03 · planned · เปิดใน ERPX
- [ ] P05-PROJECTS-04 · planned · ตรวจความถูกต้อง
- [ ] P05-PROJECTS-05 · planned · ส่งตรวจรุ่น
- [ ] P05-RECRUIT-01 · planned · กำหนดขอบเขต
- [ ] P05-RECRUIT-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-RECRUIT-03 · planned · เปิดใน ERPX
- [ ] P05-RECRUIT-04 · planned · ตรวจความถูกต้อง
- [ ] P05-RECRUIT-05 · planned · ส่งตรวจรุ่น
- [ ] P05-LEARN-01 · planned · กำหนดขอบเขต
- [ ] P05-LEARN-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-LEARN-03 · planned · เปิดใน ERPX
- [ ] P05-LEARN-04 · planned · ตรวจความถูกต้อง
- [ ] P05-LEARN-05 · planned · ส่งตรวจรุ่น
- [ ] P05-SUPPORT-01 · planned · กำหนดขอบเขต
- [ ] P05-SUPPORT-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-SUPPORT-03 · planned · เปิดใน ERPX
- [ ] P05-SUPPORT-04 · planned · ตรวจความถูกต้อง
- [ ] P05-SUPPORT-05 · planned · ส่งตรวจรุ่น
- [ ] P05-SERVICE-01 · planned · กำหนดขอบเขต
- [ ] P05-SERVICE-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-SERVICE-03 · planned · เปิดใน ERPX
- [ ] P05-SERVICE-04 · planned · ตรวจความถูกต้อง
- [ ] P05-SERVICE-05 · planned · ส่งตรวจรุ่น
- [ ] P05-LEGAL-01 · planned · กำหนดขอบเขต
- [ ] P05-LEGAL-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-LEGAL-03 · planned · เปิดใน ERPX
- [ ] P05-LEGAL-04 · planned · ตรวจความถูกต้อง
- [ ] P05-LEGAL-05 · planned · ส่งตรวจรุ่น
- [ ] P05-MANUFACTURING-01 · planned · กำหนดขอบเขต
- [ ] P05-MANUFACTURING-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-MANUFACTURING-03 · planned · เปิดใน ERPX
- [ ] P05-MANUFACTURING-04 · planned · ตรวจความถูกต้อง
- [ ] P05-MANUFACTURING-05 · planned · ส่งตรวจรุ่น
- [ ] P05-IT-01 · planned · กำหนดขอบเขต
- [ ] P05-IT-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-IT-03 · planned · เปิดใน ERPX
- [ ] P05-IT-04 · planned · ตรวจความถูกต้อง
- [ ] P05-IT-05 · planned · ส่งตรวจรุ่น
- [ ] P05-CRM-01 · planned · กำหนดขอบเขต
- [ ] P05-CRM-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-CRM-03 · planned · เปิดใน ERPX
- [ ] P05-CRM-04 · planned · ตรวจความถูกต้อง
- [ ] P05-CRM-05 · planned · ส่งตรวจรุ่น
- [ ] P05-CUSTOMER-01 · planned · กำหนดขอบเขต
- [ ] P05-CUSTOMER-02 · planned · ใช้งานแบบเดี่ยว
- [ ] P05-CUSTOMER-03 · planned · เปิดใน ERPX
- [ ] P05-CUSTOMER-04 · planned · ตรวจความถูกต้อง
- [ ] P05-CUSTOMER-05 · planned · ส่งตรวจรุ่น

## P06

- [ ] P06-LINK · planned · จับคู่บริษัทและกำหนดสิทธิ์รายแอป ประเภทข้อมูล และ Field
- [ ] P06-OFF · planned · จำลองสาขาขาดการติดต่อกับสำนักงานใหญ่ขณะนโยบายราย Field เปลี่ยน
- [ ] P06-RETRY · planned · ทดสอบการย้อนรายการในฐานเดียวและการตรวจผลอัตโนมัติข้ามเซิร์ฟเวอร์
- [ ] P06-REVOKE · planned · ตรวจว่าข้อมูลที่เลิกแชร์ไม่กลับมาจากคิวเก่าหรือการกู้สำรอง
- [ ] P06-EXIT · planned · ซ้อมถอดเซิร์ฟเวอร์อิสระและย้ายสาขาจากฐานร่วม พร้อมข้อยกเว้นราย Field

## P07

- [ ] P07-MENU · planned · สร้างเมนูและฟอร์มด้วยข้อมูลจำลองผ่าน BYOK, Local AI และ ERPX AI
- [ ] P07-REVIEW · planned · ตรวจผลกระทบการแก้เมนูและสิทธิ์เมนู รายการ และ Field
- [ ] P07-BILL · planned · ทดสอบยอด ERPX AI ตามต้นทุนที่ตรวจสอบได้บวกค่าบริการในระบบจำลอง
- [ ] P07-ENT · planned · ตรวจคำสั่งจากส่วนกลางรายแอป โมดูล และ Field พร้อมแยกสิทธิ์ Enterprise กับ Community

## P08

- [ ] P08-MATRIX · planned · จัดตารางความพร้อมต่อแอป รุ่น ระบบปฏิบัติการ และรูปแบบติดตั้ง
- [ ] P08-UPGRADE · planned · ซ้อมติดตั้ง อัปเกรด N และ N−1 คืนค่า และตรวจข้อมูล
- [ ] P08-NOTES · planned · เตรียมบันทึกรุ่น คู่มือติดตั้ง ปัญหาที่ทราบ และทางแจ้งปัญหา
- [ ] P08-RELEASE · planned · แยกการอนุมัติปล่อยรุ่นออกจากผลพัฒนาเสร็จ
