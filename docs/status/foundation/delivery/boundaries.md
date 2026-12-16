# คู่มือขอบเขต P01 — Bounded Context และย้ายแพ็กเกจ Rust

**สถานะ:** `P01-OWN` = `done` ใน [queue.json](../queue.json) หมายถึงส่งมอบแผนนี้แล้ว ไม่ยืนยันว่า crate ใหม่มีอยู่จริงหรือ runtime ทำงานแล้ว · baseline เอกสารคือ `d1f9fee6ee1be2b888a6421271c0c0aa555f23da` ใน queue.json; `b0b7373957` คือ HEAD ณ เวลาร่าง ไม่ใช่ baseline ของทะเบียน · อ้างอิง [architecture.md](../architecture.md) [README.md](../README.md) [words.md](words.md) [ADR-052](../../../adr/ADR-052-rust-backend-and-domain-aligned-frontend.md) [ADR-058](../../../adr/ADR-058-module-first-workspaces.md)

## 1. Bounded Context (DDD) — เจ้าของหนึ่งขอบเขตหนึ่งสิทธิ์เขียน

| บริบท | เจ้าของตัดสิน | ข้อมูลที่เปลี่ยนพร้อมกัน | ห้ามทำ |
|---|---|---|---|
| POS | ขายเงินสด โต๊ะ/ลิ้นชัก บิล รับชำระ | บิล POS + สถานะชำระ + command id กันซ้ำ | ลงบัญชี Finance เอง หรือตัดสินห้องว่าง PMS |
| Finance | สมุดบัญชี ภาษี งวด การลงรายการ | journal + ยอดคงเหลือ + สถานะโพสต์ | แก้สต๊อก/บิลต้นทาง หรืออนุมัติคืนเงิน |
| PMS | การจอง เข้าพัก บัญชีผู้เข้าพัก ค่าห้อง/ค่าบริการ | โฟลิโอ + รายการค่าพัก + สถานะเข้าพัก | รับเงินสดแทน POS หรือโพสต์บัญชีเอง |
| ข้ามขอบเขต | Inventory / Identity·Access | สต๊อกตามเจ้าของ / Holding·Company·Branch·สิทธิ์ | เขียนตารางของเพื่อน เรียกตารางตรง |

- แยกสิทธิ์ออกจากกฎราคา: Identity·Access และผู้กำหนดนโยบาย Holding/Branch ตัดสิน grant และเพดานราคาที่อนุญาต; PMS ตัดสินเฉพาะรายการค่าพักภายใต้เพดานนั้น ห้ามใช้ข้อมูลเก่าตัดสินสิทธิ์แทนเจ้าของสิทธิ์
- ตารางนี้คือเจ้าของงาน P01-OWN สำหรับ POS/Finance/PMS ในขอบเขตแผนนี้เท่านั้น · ชื่อกลางยึด [words.md](words.md) และ [CONTEXT-MAP.md](../../../../CONTEXT-MAP.md); ส่วนที่ words.md ยังไม่มีแถวให้ถือตารางนี้ในขอบเขต P01-OWN และแก้คำศัพท์หลักในงานเดียวกันเมื่อเปลี่ยนชื่อหรือเจ้าของ · People/HR เป็นเจ้าของ Position ตาม words.md ไม่ใช่ Business Role
- คำศัพท์ยึด [CONTEXT.md](../../../../CONTEXT.md)/[CONTEXT-MAP.md](../../../../CONTEXT-MAP.md): Holding > Company > Branch, Product ≠ Module, หนึ่งแอปประกอบหลายบริบทได้
- CQRS: `commands/` เปลี่ยนสถานะ+ตรวจสิทธิ์+กันส่งซ้ำ, `queries/` อ่านอย่างเดียว ไม่ส่งคำสั่งแฝง, อ่านล้าหลังต้องโชว์เวลาเฝ้าสังเกต
- Hexagonal: `domain/` กฎล้วน, `application/{commands,queries,ports}`, `adapters/` HTTP·คิว·SQLx, `public/` ประตูเดียวให้ผู้เรียก

## 2. ย้ายแพ็กเกจที่เสนอ (P01-OWN) — แยก PR โครงสร้างออกจาก PR พฤติกรรม

| จาก→ไป | ชื่อ crate | เหตุผล/เงื่อนไข |
|---|---|---|
| ราก `Cargo.toml` (virtual) | — | `resolver=3`, `workspace.dependencies` รวมรุ่น, lint/profile กลาง, Lead ดูแลไฟล์ร่วม |
| `platform/contracts/` | `erpx-platform-contracts` | ชนิดกลาง manifest/เวอร์ชัน API ไม่มี SQLx·Axum·Dioxus |
| `modules/pos/contracts/` (ใหม่เมื่อมีผู้ใช้ร่วม) | `erpx-pos-contracts` | คำสั่ง/ผลลัพธ์ POS ใช้ร่วม UI+server รักษา N/N-1 |
| `modules/pos/server/` คงชื่อเดิม | `erpx-pos-server` | domain/application/adapters/public อยู่เจ้าของ ไม่เปลี่ยนชื่อถ้าไม่จำเป็น |
| `modules/pos/ui/` | `erpx-pos-ui` | Dioxus หน้าธุรกิจ เรียกผ่าน contracts/public ของเจ้าของ ห้ามลิงก์ server/DB เข้า WASM |
| `modules/finance/{contracts,server,ui}` | `erpx-finance-contracts/-server/-ui` | แยกตามเงื่อนไขเดียวกับ POS สมุดบัญชีอยู่ Finance เท่านั้น |
| `modules/pms/{contracts,server,ui}` | `erpx-pms-contracts/-server/-ui` | เช่น `charge_room` PMS ตัดสินซ้ำครั้งเดียว POS เก็บอ้างอิงใบเสร็จ |
| `platform/{ui,client,runtime/ui}` | `erpx-platform-ui/-client`, runtime adapters | เลือก renderer ที่ขอบแอป ไม่ปน Blitz/DOM/Native · เฉพาะ `platform/ui` มีอยู่จริง; `platform/client` ยังไม่มีโฟลเดอร์หรือ crate ต้องสร้างใน PR โครงสร้างและตรวจก่อนจึงใช้ได้ |
| `platform/composition/` + `runtime/server/` | เดิม (ประสานงาน) | ประกอบพอร์ตเจ้าของเท่านั้น ห้ามกฎธุรกิจใหม่ ห้ามดึง renderer เข้า backend |
| `products/<id>/ui/` + `apps/<id>/src/{main,launch}.rs` | `erpx-<product>-product-ui`, `erpx-<app>-app` | จุดเปิดบาง หน้าชุดเดียวกัน standalone+Shell |

- ทะเบียน P01-OWN ต่อการย้าย: path/crate เดิม→ใหม่, เหตุผล, ผู้บริโภคใน/นอก workspace, สิทธิ์, ผลก่อน/หลัง, วิธีย้อน รักษา product/event/permission ที่เผยแพร่
- ตัวอย่าง POS→PMS: POS ส่ง `charge_room(1,500)` → PMS ตรวจเข้าพัก+ลงครั้งเดียว → Finance โพสต์เมื่อ POS ยืนยันรับเงิน ไม่มี PMS ให้ปิดฟีเจอร์ลงห้อง คงการขายปกติ

## 3. ทิศทางการพึ่งพา (อนุญาต → ห้าม)

| ผู้เรียก | พึ่งได้ | ห้าม |
|---|---|---|
| ui (POS/Finance/PMS) | contracts/public ของตน, `platform/ui` (มีอยู่จริง) | SQLx, server, ตารางเพื่อน, filesystem, `platform/client` (ยังไม่มีอยู่จริง) |
| server domain | ค่าธรรมชาติ+กฎของตน | UI·HTTP·DB·เวลา/เครือข่าย side-effect |
| application | domain + ports ประกาศไว้ | transport จริง, สถานะส่วนตัวเจ้าอื่น |
| adapters/composition | ports + runtime ร่วม | ข้ามสิทธิ์เขียนตารางเพื่อน, กฎธุรกิจใหม่ |
| enterprise (แยก repo) | API สาธารณะ Community | DB ส่วนตัว Community, พึ่งพาย้อนกลับ |

- โครงสร้าง: `apps→products/ui→modules/ui→(contracts/public)→modules/server→composition` ห้ามแอปนำโค้ดภายในแอปอื่นมาตรง · ชื่อ `platform/client` ในแผนนี้ยังไม่มีอยู่จริง ห้ามอ่านตารางข้างต้นว่า UI พึ่งได้นี้ได้ในปัจจุบัน
- ใช้ของเดิมก่อน รวมซ้ำในโมดูลเจ้าของก่อนสร้าง crate/trait ย้ายกลางเฉพาะเมื่อผู้เรียกหลายรายเปลี่ยนด้วยเหตุผลเดียวกัน (เงิน: หน่วย/ทศนิยมรวมได้ ภาษี/ปัดสดแยกตามกฎ)

## 4. ย้อนกลับ (rollback)

- ย้ายกลไก: revert เฉพาะ PR โครงสร้าง (path+ชื่อ crate+manifest) โดยไม่แตะพฤติกรรม/migration; ข้อมูล: ไม่ rollback schema เงียบ ๆ ใช้ migration ใหม่เท่านั้น
- ถ้าย้ายกระทบพฤติกรรม: หยุดงานที่พึ่งพา เทียบ path กับพ่อแม่ทั้งสอง (ตาม README M00) แก้เฉพาะจุดก่อน ไม่ reset branch ร่วม
- ตรวจผู้เรียกครบก่อนลบสำเนาเก่า วัดสำเนา/dependency/จุดแก้ก่อน-หลัง ถ้าต้องใส่เงื่อนไขรายแอปจนเดี่ยวเสีย ให้แยกกลับ

## 5. ตรวจ CI (เฉพาะงาน P01 ไม่รัน workspace ทั้งหมด)

- โครงสร้าง: `cargo metadata` ตรงแผน, `structure:check` + inventory diff ตาม README, ไม่มี WASM ดึง server (แก้ UI จุดเดียวต้องไม่คอมไพล์ Finance/PMS server)
- สัญญา: ทดสอบ N/N-1, ไม่มีสิทธิ์/คนละบริษัท/ส่งซ้ำ idempotent, ผลสำเร็จ+ชนิดข้อผิดพลาด, queries ไม่เปลี่ยนสถานะ
- แคช/build: `cargo build --timings` แยก Fresh/Compiling, บันทึก SHA+คำสั่งจริง, ผลเก่าไม่ใช่หลักฐานติดตั้งใหม่, แยก target ตาม checkout/OS/CPU/toolchain

**ข้อจำกัด:** `done` ใน [queue.json](../queue.json) หมายถึงส่งมอบเอกสารแผน P01-OWN แล้ว ไม่ยืนยันว่า crate ที่เสนอ (รวม `platform/client`) มีอยู่จริง แอปทำงาน หรือ runtime ใหม่พร้อมใช้; การเริ่มเปลี่ยน runtime อยู่ P03 ตาม [README.md](../README.md) · ต้องมีหลักฐานจาก PR โครงสร้างแยกต่างหากจึงนับว่าการย้ายเสร็จ
