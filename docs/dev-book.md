# Sổ tay phát triển

Những gì đã thử, đã vướng, và nên biết trước khi sửa.

## Giao diện

- **Treo khi mở hộp thoại**: gọi `ctx.xxx()` bên trong `ctx.memory_mut(...)` hay `ctx.input(...)` là treo vĩnh viễn vì egui khóa context. Tính giá trị ra biến trước.
- Hercules không có manifest nên trên Windows 10 vẫn là nút 3D cũ. Đó là lý do có hai skin.
- Enter trong hộp thoại bấm nút viền đậm. `Form::show` tự làm việc này, hộp thoại không cần xử lý riêng.
- Đang mở hộp thoại thì cửa sổ chính không nhận chuột: kiểm tra `App::live()` trước khi xử lý sự kiện. Đóng hộp thoại xong phải trả bàn phím về editor.
- Icon trong bộ cài CoIDE có khi có cả .gif và .png cùng tên nhưng khác hình; bản gốc dùng .gif.

## CoIDE

- `.coproj` có thuộc tính và phần tử không rõ nghĩa. `xml.rs` giữ nguyên hết, nên đừng thay bằng struct serde.
- Danh sách chip và series xếp theo thứ tự trong cơ sở dữ liệu (họ, rồi mã chip), không theo bảng chữ cái.
- Component phụ thuộc nhau: tick GPIO kéo theo RCC, M0 Cmsis Core, CMSIS BOOT. Bỏ tick chỉ xóa file còn y nguyên bản trong kho.

## Chip

- Ghi flash F0 theo nửa từ (16 bit). Lẻ byte ở cuối phải thêm 0xFF.
- Đổi RDP từ Level 1 về Level 0 xóa sạch flash. Chip ảo cũng làm vậy.
- Bước từng dòng C: bước lệnh máy cho tới khi sang dòng khác, còn lệnh gọi hàm thì đặt breakpoint tạm sau lời gọi.

## Khi thử giao diện bằng xdotool

- Không có trình quản lý cửa sổ thì phải `xdotool windowfocus` trước khi gõ.
- `xdotool key ctrl+F5` gửi kèm Alt trên Xvfb. Dùng nút trên thanh công cụ thay thế.
