# Hướng dẫn CoIDE

Tên menu và nút viết đậm là chữ thật trên màn hình, giống bản Windows 1.7.8.

## Lần đầu mở

1. Cài `gcc-arm-none-eabi` (xem README). Nếu gcc nằm trong `PATH` thì chương trình tự thấy; không thì vào **Project > Select Toolchain Path** và chọn thư mục chứa `arm-none-eabi-gcc`.
2. Project nằm ở `~/CoIDE/workspace`, mỗi project một thư mục.

## Làm một bài từ đầu

1. **Project > New Project**, đặt tên ở **Project Name:**, bấm **Next >**.
2. Chọn quả cầu **Chip**, bấm **Next >**, mở ST rồi STM32F05x, chọn STM32F051R8, bấm **Finish**.
3. Tab **Repository** mở ở trang **Peripherals**. Tick thư viện cần dùng, ví dụ GPIO. Các thư viện nó cần (M0 Cmsis Core, CMSIS BOOT, RCC) được tick theo và file được chép vào project.
4. Mở `main.c` trong khung **Project**, viết code.
5. **Project > Build** (F7). Khung **Console** hiện từng bước; dòng lỗi có gạch chân, bấm vào để nhảy tới dòng code.
6. **Flash > Program Download** để nạp, hoặc **Debug > Debug** (Ctrl+F5) để build, nạp rồi dừng ở `main`.

Khung **Components** cho biết project đang dùng thư viện nào; nhấp đúp một thư viện để xem ví dụ, bấm **view** để đọc hoặc **add** để thêm ví dụ vào project.

## Cấu hình project

**View > Configuration** có các tab **Device**, **Compile**, **Link**, **Output**, **User**, **Debugger**, **Download**. Thay đổi được ghi ngay vào `.coproj`. Hay dùng:

- tab **Compile**, ô **Optimization:**, chọn mức tối ưu; khung **Defined Symbols** thêm macro;
- tab **Link**, ô **Library:**, chọn thư viện C khi cần `printf`, `malloc`;
- tab **Debugger**, ô **Adapter**, để ST-Link, **Port** để SWD.

Nên để mức tối ưu `None (-O0)` khi debug, vì mức cao hơn làm mất biến và bước nhảy lung tung.

## Debug

| Việc | Cách làm |
|---|---|
| Đặt hoặc bỏ breakpoint | nhấp đúp lề trái của dòng, hoặc Ctrl+Shift+B |
| **Run** | F5 |
| **Suspend** | F9 |
| **Step Into** | F11 |
| **Step Over** | F10 |
| **Step Return** | Ctrl+F11 |
| **Run to Line** | Ctrl+R |
| **Terminate** | Ctrl+F5 |

Cortex-M0 chỉ có 4 breakpoint phần cứng cùng lúc.

Các khung khi debug, mở lại từ menu **View** nếu lỡ đóng:

- **Variables**: biến cục bộ. Nhấp đúp ô giá trị để sửa; nhấp chuột phải, **Number Format**, để xem dạng hex.
- **Expressions**: bấm **Add new expression** rồi gõ ví dụ `dem`, `g.GPIO_Pin`, `mang[2] + 1`, `*con_tro`. Không gán, ép kiểu hay gọi hàm được.
- **Registers**: thanh ghi lõi r0 tới psp. Giá trị vừa đổi có nền vàng.
- **Peripherals**: thanh ghi ngoại vi (GPIO, RCC, TIM...), mở từng thanh ghi để xem từng bit, nhấp đúp để ghi.
- **Memory** và **Memory Browser**: xem bộ nhớ theo địa chỉ hoặc tên biến.
- **Disassembly**: lệnh máy kèm dòng C. Bật **Instruction Stepping Mode** để bước từng lệnh.
- **Semihosting**: chữ in ra qua semihosting; phải tick **Semihosting Enable** trong tab Debugger.

## Phím tắt khi soạn thảo

| Phím | Việc |
|---|---|
| Ctrl+Space | gợi ý code |
| Ctrl+/ | **Toggle Comment** |
| Ctrl+I | **Correct Indentation** |
| Ctrl+D | xóa dòng |
| Alt+Up, Alt+Down | chuyển dòng lên, xuống |
| Ctrl+F | tìm và thay trong file |
| Ctrl+K, Ctrl+Shift+K | tìm tiếp, tìm ngược chữ đang chọn |
| Ctrl+H | **Search...** trong cả project |
| Ctrl+L | tới dòng |
| Ctrl+O | **Quick Outline** |
| Ctrl+Shift+T | mở hàm, biến, macro theo tên |
| Ctrl+Tab | **Toggle Source/Header** |
| Ctrl+Q | về chỗ sửa gần nhất |
| Alt+Left, Alt+Right | lùi, tiến theo lịch sử con trỏ |
| Ctrl+S, Ctrl+Shift+S | **Save**, **Save All** |
| Ctrl+W | đóng tab |

## Khi có lỗi

| Hiện tượng | Nguyên nhân |
|---|---|
| `'for' loop initial declarations are only allowed in C99 mode` | Đúng như bản Windows: gcc của CoIDE dùng luật C90. Khai báo biến ở đầu khối `{` |
| `undefined reference to ...` | Chưa tick thư viện tương ứng trong Repository, hoặc cần đổi **Library:** trong tab Link |
| Nạp báo không tìm thấy ST-LINK | Chưa cài luật udev (README), hoặc ST-LINK Utility đang giữ kết nối |
| Không có icon, Repository trống | Chưa chạy `stm32-setup` |
