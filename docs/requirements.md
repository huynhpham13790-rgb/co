# Yêu cầu

| Mã | Yêu cầu | Tiêu chí chấp nhận |
|---|---|---|
| REQ-01 | Các công cụ trong bản phát hành v1 chạy được trên Linux, viết bằng Rust | Build bằng `cargo build`, không cần Wine hay Java |
| REQ-02 | Giao diện và thao tác giống bản Windows, vì bài thi làm trên bản Windows | Cùng bố cục, menu, phím tắt, chữ trong hộp thoại; chỗ khác phải ghi trong khac-biet.md |
| REQ-03 | Hercules: gửi nhận qua cổng nối tiếp, TCP client, TCP server, UDP | Cú pháp macro, HEX và cách hiện ký tự như bản 3.2.8 |
| REQ-04 | ST-LINK Utility: kết nối, xem/sửa bộ nhớ, xóa, nạp, so sánh, option bytes, chế độ tự động | Nhật ký dùng cùng câu chữ với bản 4.1.0 |
| REQ-05 | ST-LINK_CLI dùng được trong script | Cùng tên lệnh với bản 3.1.0 |
| REQ-06 | CoIDE mở và tạo project `.coproj`, tick component trong Repository | File .coproj trao đổi được với bản Windows, giữ nguyên phần tử lạ |
| REQ-07 | CoIDE soạn thảo C: tô màu, gợi ý, Outline, tìm và thay | Phím tắt theo bản gốc |
| REQ-08 | CoIDE build theo luật C của gcc 4.7.4 và in log đúng dạng | Code lỗi trên Windows cũng lỗi trên Linux, ví dụ khai báo biến trong `for` |
| REQ-09 | CoIDE nạp và xóa flash qua ST-LINK | Dùng chung lõi với ST-LINK Utility |
| REQ-10 | CoIDE debug: breakpoint, bước, biến, thanh ghi, bộ nhớ, ngoại vi | Bước theo dòng C và theo lệnh máy |
| REQ-11 | Luyện được khi không có board | Chip STM32F051R8 ảo nạp, chạy và debug được |
| REQ-12 | Không đưa tài sản của hãng khác hay dữ liệu cá nhân lên repo công khai | Repo không có icon, thư viện, file nhị phân gốc; không đọc bảng người dùng của CoIDE |
| REQ-13 | Tài liệu không lỗi thời | Test tự động so tài liệu với code |
