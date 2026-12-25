# Mục lục tài liệu

| Cần gì | Đọc |
|---|---|
| Dùng chương trình | [CoIDE](huong-dan-coide.md), [ST-LINK Utility](huong-dan-stlink.md), [Hercules](huong-dan-hercules.md) |
| Biết chỗ nào khác bản Windows, chỗ nào chưa kiểm chứng | [khac-biet.md](khac-biet.md) |
| Yêu cầu của bộ công cụ | [requirements.md](requirements.md) |
| Tìm file chứa một chức năng | [module-map.md](module-map.md) |
| Hiểu các phần nối với nhau thế nào | [architecture.md](architecture.md) |
| Chạy test, kiểm tra tay | [testing.md](testing.md) |
| Vì sao chọn cách này | [decisions/](decisions/README.md) |
| Đã thử gì, vướng gì | [dev-book.md](dev-book.md) |
| Yêu cầu nào nằm ở code nào, test nào | [rtm.md](rtm.md) |

## Giữ tài liệu không lỗi thời

Sửa code thì sửa tài liệu trong cùng commit. `crates/winkit/tests/docs.rs` chạy cùng `cargo test` và báo lỗi khi:

- có file `.rs` mới chưa ghi vào module-map.md, hoặc module-map.md nhắc tới file đã xóa;
- yêu cầu trong requirements.md không có dòng trong rtm.md, hoặc rtm.md nhắc tới file, test hay ADR không tồn tại;
- liên kết giữa các file tài liệu bị gãy;
- hướng dẫn sử dụng nhắc tới một menu, nút hay phím tắt không còn trong code (chữ **đậm** trong các file huong-dan-*.md);
- hướng dẫn ST-LINK_CLI nhắc tới lệnh không có, hoặc bỏ sót lệnh;
- có ADR chưa ghi vào mục lục.
