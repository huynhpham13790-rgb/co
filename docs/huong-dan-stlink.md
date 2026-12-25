# Hướng dẫn ST-LINK Utility và ST-LINK_CLI

Tên menu và nút viết đậm là chữ thật trên màn hình, giống bản Windows 4.1.0.

## Nạp chương trình

1. Cắm board, **Target > Connect**. Khung thông tin hiện tên chip, Device ID và dung lượng flash.
2. **File > Open file...**, chọn file `.hex`, `.bin`, `.s19` hoặc `.elf`. File hiện thành một tab riêng.
3. **Target > Program && Verify...** (Ctrl+P), kiểm tra **Start address**, bấm **Start**.

Nhật ký phía dưới báo `Verification...OK` là xong. File `.bin` không chứa địa chỉ nên phải để Start address là `0x08000000`.

## Việc khác

| Việc | Menu |
|---|---|
| Xóa cả chip | **Target > Erase Chip** (Ctrl+E) |
| Xóa vài trang | **Target > Erase Sectors...** |
| So chip với file | **Target > Compare device memory with a file** |
| Tổng kiểm tra | **Target > Memory Checksum** |
| Bảo vệ đọc, ghi | **Target > Option Bytes...** (Ctrl+B) |
| Dừng, chạy, reset, xem thanh ghi lõi | **Target > MCU Core...** |
| Nạp hàng loạt | **Target > Automatic Mode...** |
| Đổi tần số, kiểu kết nối, chọn ST-LINK | **Target > Settings...** |
| Tìm, điền bộ nhớ | **Edit > Find Data** (Ctrl+F), **Edit > Fill Memory** (Ctrl+M) |

Sửa trực tiếp một ô bộ nhớ: nhấp đúp ô, gõ giá trị, Enter. Tick **LiveUpdate** để bảng tự đọc lại khi chip đang chạy.

Không kết nối được vì chương trình trong chip đã tắt chân SWD hoặc ngủ sâu: vào Settings, chọn **Connect Under Reset**.

ST-LINK firmware cũ (từ V2J15) vẫn dùng được, không phải nâng cấp. Báo `ST-LINK already used` nghĩa là chương trình khác đang giữ đầu dò: dừng debug trong CoIDE hoặc bấm **Disconnect** ở cửa sổ kia.

Muốn giữ chương trình đang có trong chip trước khi nạp cái mới:

```bash
ST-LINK_CLI -c SWD HOTPLUG -Dump 0x08000000 0x10000 cu.bin   # lưu
ST-LINK_CLI -c SWD UR -P cu.bin 0x08000000 -V -Rst           # nạp lại
```

Chuyển Read Out Protection từ Level 1 về Level 0 sẽ xóa sạch flash. Đó là cách chip hoạt động, không phải lỗi.

## ST-LINK_CLI

```bash
ST-LINK_CLI -c SWD UR -P bai1.hex -V -Rst       # nạp, kiểm tra, chạy
ST-LINK_CLI -c -r32 0x08000000 16               # đọc 16 byte
ST-LINK_CLI -c -ME                              # xóa cả chip
```

| Lệnh | Việc |
|---|---|
| `-List` | liệt kê ST-LINK đang cắm |
| `-c` | kết nối, thêm `SWD`, `SN=`, `FREQ=`, `UR` hoặc `HOTPLUG` |
| `-r8` `-r32` | đọc bộ nhớ |
| `-w8` `-w32` | ghi bộ nhớ |
| `-Rst` `-HardRst` | reset |
| `-Run` `-Halt` `-Step` | chạy, dừng, bước một lệnh |
| `-SCore` `-CoreReg` | trạng thái và thanh ghi lõi |
| `-TVolt` | điện áp chip |
| `-Cksum` `-Dump` `-CmpFile` | tổng kiểm tra, lưu bộ nhớ ra file, so với file |
| `-ME` `-SE` | xóa cả chip, xóa theo trang |
| `-P` `-V` | nạp, kiểm tra |
| `-rOB` `-OB` | đọc, ghi option bytes |
| `-Q` | không hiện tiến độ |
