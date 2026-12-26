# Sổ tay phát triển

Những gì đã thử, đã vướng, và nên biết trước khi sửa.

## Giao diện

- **Treo khi mở hộp thoại**: gọi `ctx.xxx()` bên trong `ctx.memory_mut(...)` hay `ctx.input(...)` là treo vĩnh viễn vì egui khóa context. Tính giá trị ra biến trước.
- Hercules không có manifest nên trên Windows 10 vẫn là nút 3D cũ. Đó là lý do có hai skin.
- Enter trong hộp thoại bấm nút viền đậm. `Form::show` tự làm việc này, hộp thoại không cần xử lý riêng.
- Đang mở hộp thoại thì cửa sổ chính không nhận chuột: kiểm tra `App::live()` trước khi xử lý sự kiện. Đóng hộp thoại xong phải trả bàn phím về editor.
- **Mất hàng nút dưới cùng trên GNOME Wayland**: winit tự vẽ thanh tiêu đề và trừ vào nội dung. Phải chạy qua X11, xem [ADR-008](decisions/ADR-008-x11-va-hop-chon-file.md). Lỗi này không hiện trên Xvfb.
- **Ctrl+V không dán được chữ từ chương trình khác**: eframe tắt `default-features` thì mất luôn `clipboard`, lúc đó copy và dán chỉ chạy bên trong chương trình. Giữ `clipboard` trong `Cargo.toml`.
- egui bỏ vùng chọn ngay khi nhấn chuột phải. `Form` giữ lại vùng chọn trong `held` để Copy trong menu chuột phải còn tác dụng.
- egui thu vùng chọn của ô không có bàn phím về một điểm. Đặt vùng chọn thì làm sau khi đã xin focus.
- Lệnh trong menu chạy sau khi menu đã biến mất trên màn hình (`MenuState::done`), vì hộp chọn file làm giao diện đứng chờ ngay.
- egui đổi Ctrl+C, Ctrl+X, Ctrl+V thành `Event::Copy`, `Cut`, `Paste`; `consume_key` không bắt được. `consume_key` còn bỏ qua Shift và Alt thừa; CoIDE dùng `press()`.
- Ô nhập đã đủ `char_limit` thì gõ không vào: phải chọn hết chữ sau khi xin focus.
- Test giao diện không cần màn hình: mẫu là struct `Ui` trong `main.rs` của `hercules` và `stlink-utility`. Trong test, hộp thông báo dùng chung phím với cửa sổ chính, nên phím mở hộp có thể trả lời luôn hộp đó.
- Icon trong bộ cài CoIDE có khi có cả .gif và .png cùng tên nhưng khác hình; bản gốc dùng .gif.

## CoIDE

- `.coproj` có thuộc tính và phần tử không rõ nghĩa. `xml.rs` giữ nguyên hết, nên đừng thay bằng struct serde.
- Danh sách chip và series xếp theo thứ tự trong cơ sở dữ liệu (họ, rồi mã chip), không theo bảng chữ cái.
- Component phụ thuộc nhau: tick GPIO kéo theo RCC, M0 Cmsis Core, CMSIS BOOT. Bỏ tick chỉ xóa file còn y nguyên bản trong kho.

- Không đặt `panic = "abort"`: phần cứu code chưa lưu dựa vào unwind.
- Bỏ code chưa lưu thì phải đi qua `ask_save`; sửa file ngoài editor thì dùng `reload` để còn hoàn tác được.

## Hercules

- Phím Tab đi theo `TabOrder` của form Delphi, khác thứ tự control trong file. `extract_layout.py` xếp lại khi trích; đừng sắp tay trong JSON.
- Thư viện `serialport` báo `NotFound` cả khi cổng đang bị chương trình khác giữ.
- Đóng cổng còn byte kẹt (RTS/CTS không nối) có thể treo, phải `tcflush` trước.

## Chip

- Ghi flash F0 theo nửa từ (16 bit). Lẻ byte ở cuối phải thêm 0xFF.
- Đổi RDP từ Level 1 về Level 0 xóa sạch flash. Chip ảo cũng làm vậy.
- **DBGMCU của F0 cần clock**: chưa bật bit 22 của `RCC_APB2ENR` thì ghi vào DBGMCU bị bỏ qua mà không báo lỗi. Dùng `set_dbgmcu`.
- **Watchdog cắt ngang lúc nạp**: đóng băng IWDG chỉ có tác dụng khi nhân dừng. Đoạn mã nạp trong RAM làm nhân chạy, nên phải ghi 0xAAAA vào IWDG_KR trước mỗi khối.
- **Nạp lại option bytes làm mất đường SWD**: ST-LINK vẫn trả "OK" nhưng mọi thứ đọc ra là 0. Đọc DHCSR thấy C_DEBUGEN bằng 0 nghĩa là phải vào lại chế độ SWD.
- Bước lệnh thì che ngắt, nếu không mỗi bước sẽ rơi vào trình phục vụ ngắt. Ngắt đang chờ được cho chạy hết trước mỗi bước (`serve_irq`), nhờ vậy Step Over qua `while(!co);` kết thúc được.
- Ghi option bytes làm chip dừng ở Reset_Handler. `Target::without_wrp` cho chạy lại nếu trước đó đang chạy.
- Việc đọc nền của ST-LINK Utility dùng `Worker::run_quiet`. Tính là bận thì giao diện khựng và mất focus.
- `std::process::exit` và luồng nền bỏ qua Drop, chip sẽ bị bỏ lại ở trạng thái dừng. Phải thả `Target` trước khi thoát.
- Bước từng dòng C: bước lệnh máy cho tới khi sang dòng khác, còn lệnh gọi hàm thì đặt breakpoint tạm sau lời gọi.

## Bộ gõ tiếng Việt

Bộ gõ X11 (XIM) giữ chữ đang gõ dở ở phía nó và tự vẽ, chương trình không biết là có. Những chỗ đã làm mất chữ, nay xử lý chung ở `winkit/src/ime.rs`:

- Chữ vừa chốt và phím Enter đến cùng một khung hình. Hộp thoại đọc ô nhập trước khi vẽ nên dùng chữ cũ. Phím phải đợi khung sau.
- Bấm chuột không làm bộ gõ chốt chữ. `wm::flush_ime` gửi cho chính cửa sổ mình một phím F24; bộ gõ gặp phím lạ thì nhả chữ ra. Cú bấm được giữ lại tới lúc đó.
- Nút đang mờ có thể sáng lên nhờ chữ vừa chốt, nên vẽ lại một khung rồi mới giao cú bấm.
- Hộp hỏi hiện ra trước khi chốt thì chữ đi theo cửa sổ mới và mất. Đóng cửa sổ CoIDE vì vậy chờ 80 ms.
- Thử bằng công cụ gõ nhanh hơn khoảng 20 phím một giây thì chính fcitx5 giao Enter muộn. Đó không phải lỗi của chương trình.

## Hộp thoại dùng Form

- `Form::show` tô nền cả vùng của nó. Thứ gì vẽ tay thêm thì vẽ sau, hoặc đặt `bg` trong suốt; không thì bị đè mất mà không báo lỗi.
- `Ev::Change` của ô nhập đến sau **từng ký tự**. Kiểm tra giá trị ở đó thì gõ "0x40" sẽ báo sai ngay từ chữ "0". Dùng `Ev::Enter`.

## Khi thử giao diện

Xvfb không có trình quản lý cửa sổ và không có Wayland, nên không thấy được lỗi về khung, thứ tự cửa sổ, clipboard và bàn phím. Trước khi phát hành phải thử thêm trong một phiên GNOME thật. Chạy một phiên riêng, không đụng tới desktop đang dùng:

```bash
dbus-run-session -- gnome-shell --headless --virtual-monitor 1500x900 --wayland-display wayland-9
```

- Đặt `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME` sang thư mục tạm.
- Bấm phím, chuột qua D-Bus `org.gnome.Mutter.RemoteDesktop`. Phím đầu tiên của mỗi phiên RemoteDesktop bị nuốt, gửi thử một phím Shift trước.
- Chụp ảnh qua `org.gnome.Shell.Screenshot` chỉ cho vài tên bus; đăng ký tên `org.gnome.SettingsDaemon.MediaKeys` trong phiên riêng đó là được.

Với xdotool trên Xvfb:

- Không có trình quản lý cửa sổ thì phải `xdotool windowfocus` trước khi gõ.
- `xdotool key ctrl+F5` gửi kèm Alt trên Xvfb. Dùng nút trên thanh công cụ thay thế.
