# Khác bản Windows ở đâu

Đọc trước khi thi để không bị bất ngờ. Cột cuối nói rõ vì sao hoặc mức độ chắc chắn.

## Đã chạy tới đâu trên phần cứng

Đã thử ngày 25/12/2026 với một board STM32F051R8 và ST-LINK/V2 firmware V2J25S0: nạp, xóa, option bytes, debug, semihosting đều chạy. Chi tiết ở [testing.md](testing.md).

**Chưa kiểm chứng được:**

- các thay đổi ngày 26/12/2026 với board thật: Hardware Reset, và việc mở rồi trả lại khóa ghi khi nạp;
- ST-LINK có firmware từ V2J26 trở lên và đời V3. Chúng đi qua thư viện probe-rs, một đường code khác;
- chip khác STM32F051; kết nối JTAG;
- câu chữ trong nhật ký của ST-LINK Utility và console của CoIDE khi có chip thật. Các câu lấy từ chuỗi có trong bản gốc, nhưng thứ tự và lúc hiện là suy ra;
- ba dòng `Erase: done`, `Program: done`, `Verify: done` khi CoIDE nạp xong viết theo trí nhớ, chưa thấy tận mắt trên bản gốc;
- bố cục khi debug của CoIDE dựng từ dữ liệu trong plugin, không phải từ ảnh chụp lúc debug thật;
- Hercules với cổng COM thật;
- desktop khác GNOME, và màn hình đặt tỉ lệ lẻ như 125%.

## CoIDE

| Khác | Lý do |
|---|---|
| gcc là bản của Ubuntu (đời 13 trở lên), không phải 4.7.4 | Chương trình tự thêm `-std=gnu90 -fcommon` và vài cờ cảnh báo để gcc mới xử sự như 4.7.4. Dòng lệnh in ra vẫn như bản gốc, các cờ này không hiện. Kích thước file .bin sẽ khác |
| Đăng nhập, tải lên, cập nhật Repository không dùng được | Máy chủ CooCox đã đóng |
| Tên tác giả của thư viện cộng đồng hiện là `(Author not verified)` | Tên thật nằm trong bảng người dùng có email và số điện thoại, cố ý không đọc |
| Bảng Drivers có cột Description thay cho Device-Supported, Interface | Dữ liệu tương ứng chưa được nhập |
| Mở project Keil `.uvproj` không được | Chưa làm |
| Debug in RAM không dùng được, chỉ Debug in Flash | Chưa làm |
| Toggle Watchpoint luôn mờ | Chưa làm |
| Peripherals: sửa ngay trong bảng, không có hộp Register Detail | Chưa làm |
| Preferences có thêm khung Text Editors ở trang General (tab, số dòng, cỡ chữ), các trang khác không đổi được | Gom các mục hay dùng vào một chỗ |
| Menu chuột phải của project thiếu Team, Compare With, Restore from Local History | Chưa làm |
| Expressions không gán, ép kiểu, gọi hàm; con trỏ lấy từ mảng phải viết `mang[i]` | Có bộ tính riêng thay cho gdb |
| Một số component trong Repository tick vào thì báo không có file | Bộ cài chỉ có tên của chúng, máy chủ CooCox đã đóng |
| Mark Occurrences tô mọi chỗ trùng tên trong file, kể cả biến cục bộ cùng tên ở hàm khác | Không có bộ phân tích C đầy đủ |
| Ctrl+F6 chuyển thẳng sang tab kế, không hiện danh sách | Chưa làm |
| Chương trình hỏng giữa chừng thì code chưa lưu nằm trong file `.recovered`, lần mở sau hỏi có lấy lại không | Bản gốc không có, thêm để không mất code |
| Không kết nối được chip thì in thêm một dòng nguyên nhân | Để biết đường sửa |
| Đường dẫn dạng `/home/...` thay cho `C:\...` | Linux |

## ST-LINK Utility

| Khác | Lý do |
|---|---|
| Printf via SWO viewer chỉ mở được hộp thoại | Cortex-M0 không có chân SWO; dùng UART với Hercules |
| Firmware update báo dùng công cụ của ST | Không tự nạp firmware cho đầu dò |
| Add External Loader không nạp được file `.stldr` | Không cần với bài STM32F0 |
| Từ chối đặt Read Out Protection Level 2 | Level 2 khóa chip vĩnh viễn |
| Option bytes chỉ làm được với dòng F0, F1, F3 | Dòng khác vẫn nạp flash được |
| ST-LINK V3 chỉ hiện tên, không hiện số phiên bản firmware | Chưa có đầu dò V3 để thử |
| Automatic Mode gặp chip đang khóa đọc hoặc khóa ghi thì báo lỗi và bỏ qua board đó | Không tự mở khóa khi chưa hỏi |
| Core Reset với ST-LINK firmware từ V2J26 vẫn là System Reset | Chưa nối phần này với probe-rs |
| Câu hỏi khi mở khóa, khi file đổi trên đĩa và khi thoát là tự viết | Chưa thấy câu gốc |
| Firmware dưới V2J26 chỉ nạp được dòng F0, F1, F3 | Xem [ADR-007](decisions/ADR-007-stlink-firmware-cu.md) |

## Hercules

| Khác | Lý do |
|---|---|
| Tab UDP Setup, và phần TEA, FW update trong Test Mode không chạy | Chỉ dùng với bộ chuyển đổi mạng của HW group |
| Mở TCP Server hoặc UDP ở cổng dưới 1024 (như 23) bị từ chối | Linux chỉ cho quản trị viên dùng các cổng đó. Dùng cổng khác, ví dụ 2323, ở cả hai phía |
| Không mở được cổng COM thì có thêm hộp thoại nói nguyên nhân | Trên Linux hay gặp lỗi quyền và cổng đang bị giữ |
| Nhấp chuột phải vào khung lớn thì đoạn đang chọn mất màu, Copy vẫn chép đúng | Giới hạn của egui |
| Tên cổng là `/dev/ttyUSB0` thay cho COM3 | Linux |

## Mọi chương trình

- Font là font có sẵn trên Linux (Liberation Sans, Liberation Mono) thay cho Tahoma và Courier New, nên bề rộng chữ lệch một chút.
- Gõ tiếng Việt: chữ đang gõ dở nằm trong ô nhỏ của bộ gõ (fcitx5, ibus) cạnh con trỏ rồi mới vào bài, không hiện thẳng như UniKey.
- Khung cửa sổ, nút thu nhỏ và đóng do môi trường desktop vẽ.
- Hộp chọn file vẽ theo hộp của Windows, nhưng cột trái chỉ có Desktop, Downloads, Documents, CoIDE workspace, Home, Computer.
