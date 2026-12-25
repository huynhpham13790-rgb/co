# ADR-003: Nói chuyện với ST-LINK bằng probe-rs

- Ngày: 25/12/2026
- Trạng thái: áp dụng cho firmware từ J26; bản cũ hơn theo [ADR-007](ADR-007-stlink-firmware-cu.md)
- Người duyệt: chưa có, do Claude đề xuất khi viết code

## Bối cảnh

Cần đọc, ghi, debug qua ST-LINK V2 trên Linux, từ Rust.

## Các cách đã cân nhắc

- **Gọi OpenOCD hoặc st-flash**: thêm phụ thuộc, khó lấy tiến độ và lỗi chi tiết.
- **Tự viết giao thức ST-LINK**: nhiều việc, dễ sai khi chưa có board để thử.
- **probe-rs**: thư viện Rust hỗ trợ sẵn ST-LINK V2, V2-1, V3 và thuật toán flash của các dòng chip.

## Quyết định

Dùng probe-rs. Riêng flash và option bytes của F0, F1, F3 làm trực tiếp qua thanh ghi FPEC, vì cần xóa từng trang, WRP, RDP và nhật ký giống ST-LINK Utility.

## Hệ quả

Không cần cài công cụ ngoài. Không đọc được phiên bản firmware của ST-LINK. Option bytes chỉ có cho F0, F1, F3.
