# Hướng dẫn Hercules

Tên tab và nút viết đậm là chữ thật trên màn hình, giống bản Windows 3.2.8.

## Xem dữ liệu UART từ board

1. Cắm mạch USB-UART. Trên Linux cổng tên là `/dev/ttyUSB0` hoặc `/dev/ttyACM0` thay cho COM3.
2. Tab **Serial**: chọn cổng ở **Name**, tốc độ ở **Baud**, các ô còn lại thường để 8, none, OFF.
3. Bấm **Open**. Dữ liệu nhận hiện trong khung lớn; gõ phím trong khung đó là gửi ngay từng ký tự.

Báo không mở được cổng: tài khoản chưa thuộc nhóm `dialout` (xem README), hoặc chương trình khác đang giữ cổng.

## Ba ô gửi ở dưới

Gõ chuỗi, bấm **Send**. Chuỗi hiểu các ký hiệu:

| Gõ | Gửi |
|---|---|
| `<CR><LF>` | ký tự điều khiển theo tên (NUL, ESC, XON...) |
| `$0D` | một byte viết bằng 2 chữ số hex |
| `#013` | một byte viết bằng đúng 3 chữ số thập phân |
| `##` `$$` `<<` | chính các ký tự # $ < |

Tick **HEX** thì cả ô là các byte hex: `48 65 79` hoặc `486579`.

Nhấp chuột phải vào khung lớn để xóa màn hình, hiện dạng hex, ghi log ra file.

## Mạng

- Tab **TCP Client**: nhập địa chỉ và cổng, bấm **Connect**.
- Tab **TCP Server**: nhập cổng, bấm **Listen**; **Clients count:** cho biết có mấy máy đang nối vào.
- Tab **UDP**: nhập địa chỉ, cổng gửi, cổng nghe, bấm **Listen**.

Trên Linux, cổng nghe dưới 1024 cần quyền quản trị; hãy dùng số lớn hơn.
