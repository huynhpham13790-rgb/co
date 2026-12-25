# ADR-005: Giữ luật C của gcc 4.7.4 trên gcc đời mới

- Ngày: 25/12/2026
- Trạng thái: áp dụng
- Người duyệt: chưa có, do Claude đề xuất khi viết code

## Bối cảnh

CoIDE đi cùng gcc 4.7.4 (2013), mặc định C90. Ubuntu chỉ có gcc 13 trở lên, mặc định C17. Code viết quen trên Linux có thể lỗi trong phòng thi.

## Các cách đã cân nhắc

- Dùng thẳng gcc mới: `for (int i...)` chạy trên Linux nhưng lỗi khi thi.
- Bắt cài gcc 4.7.4 cho Linux: bản 32-bit cũ, khó cài.
- Thêm cờ để gcc mới xử sự như bản cũ.

## Quyết định

Hàm `compat` trong `build.rs` thêm `-std=gnu90 -fcommon` và tắt các cảnh báo chỉ gcc mới có, khi gcc từ đời 5 trở lên. Dòng lệnh in trong Console không hiện các cờ này để vẫn giống bản gốc.

## Hệ quả

Lỗi cú pháp và cảnh báo thường gặp giống bản Windows. Mã máy sinh ra khác nên kích thước file và địa chỉ hàm khác. Ai chọn đúng gcc 4.7.4 trong Select Toolchain Path thì không có cờ nào được thêm.
