# ADR-007: Driver riêng cho ST-LINK/V2 firmware cũ

- Ngày: 25/12/2026
- Trạng thái: áp dụng, bổ sung cho [ADR-003](ADR-003-probe-rs.md)
- Người duyệt: chưa có, do Claude đề xuất sau lần thử board đầu tiên

## Bối cảnh

ST-LINK trên board của người dùng có firmware V2J25S0. probe-rs từ chối mọi bản dưới J26, nên không chương trình nào kết nối được. ST-LINK Utility 4.1.0 vẫn dùng bình thường với bản này và chỉ báo "Need Update" khi dưới J22.

## Các cách đã cân nhắc

- **Bắt người dùng nâng firmware**: phải có máy Windows hoặc công cụ Java của ST, và board ở lớp vẫn là bản cũ.
- **Sửa probe-rs**: probe-rs dựa vào lệnh chọn AP có từ J28 và lệnh 16 bit có từ J26, sửa sâu và phải tự duy trì.
- **Gọi OpenOCD**: thêm phụ thuộc và một tiến trình nữa.
- **Tự viết phần giao thức cần dùng**: chừng 500 dòng, thử được ngay trên board thật.

## Quyết định

`stlink_v2.rs` nói thẳng giao thức USB khi đầu dò là V2 hoặc V2-1 có firmware dưới J26. Bản mới hơn và đời V3 vẫn đi qua probe-rs.

Trước J26 không có lệnh ghi 16 bit mà flash F0 chỉ nhận nửa từ, nên flash được ghi bằng một đoạn mã nhỏ chạy trong RAM. Mã nguồn của `LOADER`, dịch bằng `arm-none-eabi-as`:

```
@ r0 = nguồn, r1 = đích, r2 = số nửa từ, r3 = khối FLASH, r6 = 0xffff
vong: ldrh r4,[r0]
      cmp  r4,r6
      beq  qua
      strh r4,[r1]
cho:  ldr  r5,[r3,#0xc]      @ FLASH_SR
      lsls r7,r5,#31         @ BSY
      bne  cho
      movs r7,#0x14          @ PGERR, WRPRTERR
      tst  r5,r7
      bne  het
qua:  adds r0,#2
      adds r1,#2
      subs r2,#1
      bne  vong
het:  bkpt #0
```

## Hệ quả

- Firmware J15 tới J25 dùng được với STM32F0, F1, F3. Dòng chip khác với firmware cũ thì đọc và debug được, chưa nạp được.
- Mới thử trên một board: STM32F051R8, V2J25S0. Chưa thử F1, F3, JTAG, V2-1.
- Đường probe-rs (firmware từ J26) chưa được thử với phần cứng nào.
