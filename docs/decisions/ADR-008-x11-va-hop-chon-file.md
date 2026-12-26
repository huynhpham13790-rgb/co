# ADR-008: Chạy qua X11 và tự vẽ hộp chọn file

- Ngày: 26/12/2026
- Trạng thái: đang dùng

## Bối cảnh

Ubuntu mặc định dùng GNOME trên Wayland. GNOME không vẽ khung cho cửa sổ Wayland, nên winit tự vẽ thanh tiêu đề rồi trừ 28 điểm vào vùng nội dung. Các hộp thoại có kích thước cố định theo bản Windows nên bị cắt mất hàng dưới cùng, đúng chỗ có nút Start, Next, OK.

Hộp chọn file lúc đầu là hộp của desktop, gọi qua portal. Nó không gắn được vào cửa sổ X11, nên trốn ra sau cửa sổ chính và trông như chương trình bị treo. Nó cũng không giống hộp của Windows.

## Các cách đã cân nhắc

- **Cộng thêm 28 điểm khi chạy Wayland**: mỗi desktop xử sự một kiểu, và cửa sổ Wayland không tự đặt được vị trí hay thứ tự trên dưới.
- **Dùng GTK**: thêm một thư viện lớn chỉ để có hộp chọn file.
- **Chạy qua X11 và tự vẽ hộp chọn file bằng `winkit`**: khung do desktop vẽ, kích thước nội dung đúng từng điểm, giao diện giống Windows.

## Quyết định

Có biến `DISPLAY` thì luôn dùng X11 (XWayland trên máy Wayland). Không có thì mới dùng Wayland.

Hộp chọn file là một tiến trình con của chính chương trình đang chạy. Nhờ vậy chỗ gọi vẫn viết tuần tự như với `rfd`: hỏi file, nhận đường dẫn, làm tiếp.

## Hệ quả

- Máy Wayland không cài XWayland sẽ gặp lại lỗi mất hàng dưới. Ubuntu cài sẵn.
- Màn hình đặt tỉ lệ lẻ (125%, 150%) có thể hơi mờ vì XWayland phóng ảnh lên.
- Trong lúc hộp chọn file mở, cửa sổ chính đứng yên. `wm.rs` tắt `_NET_WM_PING` để GNOME không báo "không phản hồi".
