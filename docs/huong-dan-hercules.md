# Hướng dẫn Hercules

Tên tab và nút viết đậm là chữ thật trên màn hình, giống bản Windows 3.2.8.

## Xem dữ liệu UART từ board

1. Cắm mạch USB-UART. Trên Linux cổng tên là `ttyUSB0` hoặc `ttyACM0` thay cho COM3.
2. Tab **Serial**: chọn cổng ở **Name**, tốc độ ở **Baud**, các ô còn lại thường để 8, none, OFF. Cắm mạch sau khi đã mở chương trình thì thả danh sách **Name** xuống lần nữa là thấy cổng mới.
3. Bấm **Open**. Dữ liệu nhận hiện trong khung lớn; gõ phím trong khung đó là gửi ngay từng ký tự.

Để **Mode** là Free. PortStore test và Setup tự đổi **Baud**, **Parity**, **Handshake**; chọn lại Free thì các ô đó về như cũ.

Không mở được cổng thì khung lớn hiện dòng đỏ và có hộp thoại nói nguyên nhân: chưa cắm mạch, chương trình khác đang giữ cổng, hoặc tài khoản chưa thuộc nhóm `dialout` (xem README; thêm vào nhóm xong phải đăng xuất rồi đăng nhập lại).

## Ba ô gửi ở dưới

Gõ chuỗi, bấm **Send** hoặc phím F1, F2, F3 cho ô thứ nhất, hai, ba. Enter trong ô không gửi, giống bản Windows. Không tự thêm xuống dòng: cần thì gõ `<CR><LF>` ở cuối. Chuỗi hiểu các ký hiệu:

| Gõ | Gửi |
|---|---|
| `<CR><LF>` | ký tự điều khiển theo tên (NUL, ESC, XON...) |
| `$0D` | một byte viết bằng 2 chữ số hex |
| `#013` | một byte viết bằng đúng 3 chữ số thập phân |
| `##` `$$` `<<` | chính các ký tự # $ < |

Tick **HEX** thì cả ô là các byte hex: `48 65 79` hoặc `486579`.

## Menu chuột phải của khung lớn

- **Clear Window** xóa màn hình.
- Xem dạng hex: chọn **Special Chars** khác **Text Mode** trước, rồi **HEX Enable** mới bấm được.
- **Log to File** ghi dữ liệu nhận ra file; **Send File** gửi cả file.
- **Copy to Clipboard** (Ctrl+C) chỉ chép đoạn đang quét chọn, chưa chọn gì thì không chép.
- **Send Clipboard As Text (max. 1024 Bytes)** (Ctrl+V) gửi chữ trong clipboard, mỗi lần xuống dòng gửi CR LF.

Khung chỉ giữ khoảng 5000 ký tự; dài hơn thì phần cũ bị bỏ và trên cùng có dòng "The oldest data was removed. Continue...". Muốn giữ nhiều hơn: nhấp chuột phải vào chỗ trống trên dải tab, chọn **Properties...**, sửa **Maximal length (kB)**. Cần đủ dữ liệu thì ghi log.

## Mạng

- Tab **TCP Client**: nhập địa chỉ và cổng, bấm **Connect**.
- Tab **TCP Server**: nhập cổng, bấm **Listen**; **Clients count:** cho biết có mấy máy đang nối vào. Nhấp vào một ký tự trong khung nhận, khung **Cursor decode** hiện mã hex và thập phân của ký tự đứng trước con trỏ.
- Tab **UDP**: nhập địa chỉ, cổng gửi, cổng nghe, bấm **Listen**.

Trên Linux, cổng nghe dưới 1024 cần quyền quản trị; hãy dùng số lớn hơn.
