# ADR-001: Tự vẽ giao diện Windows bằng egui

- Ngày: 25/12/2026
- Trạng thái: áp dụng
- Người duyệt: chưa có, do Claude đề xuất khi viết code

## Bối cảnh

Bài thi làm trên bản Windows nên từng nút phải ở đúng chỗ. Yêu cầu là viết bằng Rust.

## Các cách đã cân nhắc

- **Wine**: giống tuyệt đối nhưng không phải viết lại, và driver ST-LINK không chạy.
- **GTK hoặc Qt**: control có hình dạng và khoảng cách riêng, khó đặt đúng tọa độ.
- **egui, tự vẽ control**: đặt được từng điểm ảnh, không phụ thuộc theme của máy.
- **Dịch lại code đã dịch ngược**: CoIDE là Java nên đọc được, nhưng dựa trên Eclipse; Hercules và ST-LINK Utility là mã máy.

## Quyết định

Dùng egui với crate `winkit` tự vẽ control. Tọa độ và nhãn của Hercules, ST-LINK Utility trích từ resource trong .exe. Hành vi đo trên bản gốc và viết code mới.

## Hệ quả

Giống bản gốc trên mọi máy Linux. Đổi lại phải tự làm những thứ toolkit có sẵn như menu, thanh cuộn, ô soạn thảo; trình đọc màn hình không dùng được.
