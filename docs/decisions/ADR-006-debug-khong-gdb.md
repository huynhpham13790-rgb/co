# ADR-006: Tự làm phần debug, không gọi gdb

- Ngày: 25/12/2026
- Trạng thái: áp dụng
- Người duyệt: chưa có, do Claude đề xuất khi viết code

## Bối cảnh

CoIDE gốc dùng gdb qua giao diện Eclipse. Bản Linux cần hiện biến, chồng hàm, bước từng dòng.

## Các cách đã cân nhắc

- **arm-none-eabi-gdb hoặc gdb-multiarch**: đầy đủ nhưng thêm một gói phải cài, một tiến trình và giao thức MI phải theo dõi.
- **Đọc DWARF bằng gimli**: tự làm, dùng chung kết nối với phần nạp.

## Quyết định

`dwarf.rs` đọc DWARF trong .elf bằng gimli; `debug.rs` điều khiển chip. Giá trị in ra theo cách gdb in.

## Hệ quả

Không cần cài gdb và chạy được với chip ảo. Expressions chỉ hiểu phép tính thường; chưa có watchpoint.
