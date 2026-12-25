# Khác bản Windows ở đâu

Đọc trước khi thi để không bị bất ngờ. Cột cuối nói rõ vì sao hoặc mức độ chắc chắn.

## Chưa kiểm chứng được

Lúc viết chưa có board và ST-LINK để cắm thử, nên những thứ sau **mới chạy với chip ảo**:

- nạp, xóa, đọc, debug qua ST-LINK thật (phần này dùng thư viện probe-rs);
- câu chữ trong nhật ký của ST-LINK Utility và console của CoIDE sau khi kết nối chip thật. Các câu lấy từ chuỗi có trong bản gốc, nhưng thứ tự và lúc hiện là suy ra;
- ba dòng `Erase: done`, `Program: done`, `Verify: done` khi CoIDE nạp xong viết theo trí nhớ, chưa thấy tận mắt trên bản gốc;
- bố cục khi debug của CoIDE dựng từ dữ liệu trong plugin, không phải từ ảnh chụp lúc debug thật;
- Hercules với cổng COM thật, giao diện trên Wayland.

Có board rồi thì làm theo mục "Kiểm tra tay với board" trong [testing.md](testing.md) và cập nhật trang này.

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
| Trang Preferences chỉ để xem, đổi giá trị không có tác dụng | Chưa làm |
| Menu chuột phải của project thiếu Team, Compare With, Restore from Local History | Chưa làm |
| Expressions không gán, ép kiểu, gọi hàm; con trỏ lấy từ mảng phải viết `mang[i]` | Có bộ tính riêng thay cho gdb |
| Tick component mà file đã có sẵn trong project thì giữ file cũ, không hỏi | Tránh ghi đè code |
| Đường dẫn dạng `/home/...` thay cho `C:\...` | Linux |

## ST-LINK Utility

| Khác | Lý do |
|---|---|
| Printf via SWO viewer chỉ mở được hộp thoại | Cortex-M0 không có chân SWO; dùng UART với Hercules |
| Firmware update báo dùng công cụ của ST | Không tự nạp firmware cho đầu dò |
| Add External Loader không nạp được file `.stldr` | Không cần với bài STM32F0 |
| Từ chối đặt Read Out Protection Level 2 | Level 2 khóa chip vĩnh viễn |
| Option bytes chỉ làm được với dòng F0, F1, F3 | Dòng khác vẫn nạp flash được |
| Không hiện phiên bản firmware của ST-LINK | probe-rs không cho đọc |

## Hercules

| Khác | Lý do |
|---|---|
| Tab UDP Setup, và phần TEA, FW update trong Test Mode không chạy | Chỉ dùng với bộ chuyển đổi mạng của HW group |
| Tên cổng là `/dev/ttyUSB0` thay cho COM3 | Linux |

## Mọi chương trình

- Font là font có sẵn trên Linux (Liberation Sans, Liberation Mono) thay cho Tahoma và Courier New, nên bề rộng chữ lệch một chút.
- Khung cửa sổ, nút thu nhỏ và đóng do môi trường desktop vẽ.
- Hộp chọn file là hộp của desktop.
