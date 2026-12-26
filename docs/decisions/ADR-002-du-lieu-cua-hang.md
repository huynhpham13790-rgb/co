# ADR-002: Không đưa dữ liệu của hãng vào repo

- Ngày: 25/12/2026
- Trạng thái: áp dụng
- Người duyệt: chưa có, do Claude đề xuất khi viết code

## Bối cảnh

Icon, thư viện ngoại vi, danh sách chip thuộc về CooCox, ST, HW group, Eclipse. Repo để công khai. Cơ sở dữ liệu của CoIDE còn có bảng `user` chứa email và số điện thoại của khoảng 200 người thật.

## Các cách đã cân nhắc

- Chép thẳng vào repo: tiện nhưng phát tán lại tài sản của người khác và dữ liệu cá nhân.
- Vẽ lại icon: không giống bản gốc.
- Lấy từ bộ cài trên máy người dùng.

## Quyết định

`stm32-setup` đọc bộ cài mà người dùng đã có và để kết quả ở `~/.local/share/stm32-tools`. Nó không đọc bảng `user`, nên tên tác giả hiện là "(Author not verified)". Repo chỉ có tọa độ và nhãn control.

## Hệ quả

Phải chạy thêm một bước khi cài. Chưa chạy thì chương trình vẫn mở được nhưng thiếu icon và Repository trống. Mô tả của vài thư viện có email do tác giả tự ghi; chúng chỉ nằm trên máy người dùng.
