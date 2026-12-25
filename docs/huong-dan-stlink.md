# Hướng dẫn ST-LINK Utility và ST-LINK_CLI

Tên menu và nút viết đậm là chữ thật trên màn hình, giống bản Windows 4.1.0.

## Nạp chương trình

1. Cắm board, **Target > Connect**. Khung thông tin hiện tên chip, Device ID và dung lượng flash.
2. **File > Open file...**, chọn file `.hex`, `.bin`, `.s19` hoặc `.elf`. File hiện thành một tab riêng.
3. **Target > Program && Verify...** (Ctrl+P), kiểm tra **Start address**, bấm **Start**.

Nhật ký phía dưới báo `Verification...OK` là xong. File `.bin` không chứa địa chỉ nên phải để Start address là `0x08000000`.

Dịch lại rồi nạp tiếp thì không phải mở lại file: chương trình thấy file trên đĩa đã đổi sẽ tự nạp lại và ghi một dòng vào nhật ký. Nếu file đang có chỗ sửa chưa lưu thì nó hỏi trước.

Chip đang bật **Read Out Protection** hoặc khóa ghi: chương trình hỏi có mở khóa không, đồng ý thì nạp tiếp luôn. Mở Read Out Protection sẽ xóa sạch flash. Khóa ghi được bật lại như cũ sau khi nạp xong.

## Việc khác

| Việc | Menu |
|---|---|
| Xóa cả chip | **Target > Erase Chip** (Ctrl+E) |
| Xóa vài trang | **Target > Erase Sectors...** |
| So chip với file | **Target > Compare device memory with a file** |
| Tổng kiểm tra vùng nhớ ghi ở hai ô **Address** và **Size** | **Target > Memory Checksum**, kết quả nằm trong nhật ký |
| Bảo vệ đọc, ghi | **Target > Option Bytes...** (Ctrl+B) |
| Dừng, chạy, reset, xem thanh ghi lõi | **Target > MCU Core...** |
| Nạp hàng loạt | **Target > Automatic Mode...** |
| Đổi tần số, kiểu kết nối, chọn ST-LINK | **Target > Settings...** |
| Tìm, điền bộ nhớ | **Edit > Find Data** (Ctrl+F), **Edit > Fill Memory** (Ctrl+M) |

Sửa trực tiếp một ô bộ nhớ: nhấp đúp ô, gõ giá trị, Enter. Esc để bỏ.

Chọn nhiều ô: kéo chuột, hoặc giữ Shift rồi bấm chuột hay phím mũi tên. Ctrl+C chép, Ctrl+V dán từ ô đang chọn trở đi, Ctrl+X và Delete điền `FF`. Ở tab **Device Memory** các lệnh này ghi thẳng xuống chip.

**Find Data** tìm từ sau ô đang chọn, tới cuối thì quay lại đầu. F3 tìm tiếp.

Tick **LiveUpdate** để bảng tự đọc lại khi chip đang chạy, ô vừa đổi có nền đỏ. Rút board thì LiveUpdate tự tắt và thanh trạng thái về `Disconnected`.

**Reset Mode** trong Settings áp dụng khi kết nối kiểu **Normal** và khi chạy chương trình sau lúc nạp.

Đóng cửa sổ giữa lúc đang nạp thì chương trình làm xong việc rồi mới đóng. Còn chỗ sửa chưa lưu thì nó hỏi.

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
