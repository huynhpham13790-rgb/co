# Hướng dẫn CoIDE

Tên menu và nút viết đậm là chữ thật trên màn hình, giống bản Windows 1.7.8.

## Lần đầu mở

1. Cài `gcc-arm-none-eabi` (xem README). Nếu gcc nằm trong `PATH` thì chương trình tự thấy; không thì vào **Project > Select Toolchain Path** và chọn thư mục chứa `arm-none-eabi-gcc`.
2. Project nằm ở `~/CoIDE/workspace`, mỗi project một thư mục.

## Làm một bài từ đầu

1. **Project > New Project**, đặt tên ở **Project Name:**, bấm **Next >**.
2. Chọn quả cầu **Chip**, bấm **Next >**, mở ST rồi STM32F05x, chọn STM32F051R8, bấm **Finish**.
3. Tab **Repository** mở ở trang **Peripherals**. Tick thư viện cần dùng, ví dụ GPIO. Các thư viện nó cần (M0 Cmsis Core, CMSIS BOOT, RCC) được tick theo và file được chép vào project. Nếu project đã có file cùng tên nhưng nội dung khác, hộp **File already exists** hỏi có ghi đè không: chọn No để giữ file của bạn, **Cancel** thì không thêm gì.
4. Mở `main.c` trong khung **Project**, viết code. Trong cây này dùng được phím mũi tên, Home, End và Enter.
5. **Project > Build** (F7). Khung **Console** hiện từng bước; dòng lỗi có gạch chân, bấm vào để nhảy tới dòng code. File chưa lưu được lưu trước khi build. **Project > Clean** xóa kết quả build.
6. **Flash > Program Download** để nạp, hoặc **Debug > Debug** (Ctrl+F5) để build, nạp rồi dừng ở `main`.

Khung **Components** cho biết project đang dùng thư viện nào; nhấp đúp một thư viện để xem ví dụ, bấm **view** để đọc hoặc **add** để thêm ví dụ vào project.

Một số component trong kho chỉ còn tên, không còn file. Tick vào thì chương trình báo và không thêm.

## Lưu file

- Đóng tab, đóng project, mở hay tạo project khác, thoát chương trình: còn code chưa lưu thì hộp **Save Resource** hỏi trước. **Cancel** là ở lại, không mất gì.
- Hộp **Update conflict** hiện khi file đã bị chương trình khác sửa sau lúc mở. Chọn No nếu chưa chắc, code của bạn vẫn còn trong editor.
- Nếu chương trình thoát đột ngột vì lỗi, code chưa lưu được ghi vào file `tên-file.recovered` cạnh file gốc (không ghi được ở đó thì vào `~/.config/stm32-tools`). Lần mở sau, hộp **Recovered files** liệt kê và hỏi có mở không. File gốc không bị đụng tới, tự chép phần cần giữ sang.
- File giữ nguyên bảng mã khi lưu: UTF-8, UTF-8 có BOM, hoặc bảng mã Windows cũ.

## Cấu hình project

**View > Configuration** có các tab **Device**, **Compile**, **Link**, **Output**, **User**, **Debugger**, **Download**. Thay đổi được ghi ngay vào `.coproj`. Hay dùng:

- tab **Compile**, ô **Optimization:**, chọn mức tối ưu; khung **Defined Symbols** thêm macro;
- tab **Link**, ô **Library:**, chọn thư viện C khi cần `printf`, `malloc`;
- tab **Debugger**, ô **Adapter**, để ST-Link, **Port** để SWD.

Địa chỉ hay kích thước vùng nhớ gõ sai trong tab **Link** hiện dòng chữ đỏ và không build được cho tới khi sửa.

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

## Tùy chọn của editor

**Edit > Preferences**, trang **General**, khung **Text Editors**: **Displayed tab width:**, **Insert spaces for tabs**, **Show line numbers**, **Text font size (points):**. Bấm **Apply** hoặc **OK** để dùng ngay, **Restore Defaults** để về mặc định. Các trang khác không có gì để chỉnh.

Đặt con trỏ vào một tên thì mọi chỗ có tên đó trong file được tô nền. Bật tắt bằng nút cây bút trên thanh công cụ hoặc Alt+Shift+O.

## Phím tắt khi soạn thảo

| Phím | Việc |
|---|---|
| Ctrl+Space | gợi ý code |
| Alt+/ | điền nốt từ theo các từ đã có trong file, bấm tiếp để đổi từ khác |
| Ctrl+/ | **Toggle Comment** |
| Ctrl+Shift+/, Ctrl+Shift+\ | **Add Block Comment**, **Remove Block Comment** |
| Ctrl+I | **Correct Indentation**: dòng đang đứng hoặc các dòng đang chọn |
| Ctrl+Shift+F | **Format**: vùng đang chọn, không chọn gì thì cả file |
| Ctrl+D | xóa dòng |
| Alt+Up, Alt+Down | chuyển dòng lên, xuống |
| Ctrl+Alt+Up, Ctrl+Alt+Down | chép dòng lên, xuống |
| Shift+Enter, Ctrl+Shift+Enter | thêm dòng trống ở dưới, ở trên |
| Ctrl+Shift+X, Ctrl+Shift+Y | đổi vùng chọn thành chữ HOA, chữ thường |
| Ctrl+Shift+P | nhảy tới ngoặc đi cặp |
| Insert | đổi giữa **Smart Insert** và **Overwrite**, xem ở thanh trạng thái |
| Ctrl+Insert, Shift+Insert, Shift+Delete | chép, dán, cắt |
| Ctrl+F | tìm và thay trong file |
| Ctrl+K, Ctrl+Shift+K | tìm tiếp, tìm ngược chữ đang chọn; không chọn gì thì chữ của lần tìm trước |
| Ctrl+H | **Search...** trong cả project |
| Ctrl+L | tới dòng |
| Ctrl+O | **Quick Outline** |
| Ctrl+Shift+T | mở hàm, biến, macro theo tên |
| Ctrl+Tab | **Toggle Source/Header** |
| Ctrl+Q | về chỗ sửa gần nhất |
| Alt+Left, Alt+Right | lùi, tiến theo lịch sử con trỏ |
| Ctrl+S, Ctrl+Shift+S | **Save**, **Save All** |
| Ctrl+W, Ctrl+F4 | đóng tab |
| Ctrl+Shift+W | đóng mọi tab |
| Ctrl+F6, Ctrl+Shift+F6 | sang tab kế, tab trước |
| Ctrl+M | phóng to khung đang dùng, bấm lại để thu về |
| Alt+F, Alt+E... | mở menu theo chữ cái đầu: File, Edit... |

## Khi có lỗi

| Hiện tượng | Nguyên nhân |
|---|---|
| `'for' loop initial declarations are only allowed in C99 mode` | Đúng như bản Windows: gcc của CoIDE dùng luật C90. Khai báo biến ở đầu khối `{` |
| `undefined reference to ...` | Chưa tick thư viện tương ứng trong Repository, hoặc cần đổi **Library:** trong tab Link |
| `Connect failed, check config and cable connection` | Đọc dòng ngay dưới để biết nguyên nhân thật. Hay gặp nhất: chưa cắm ST-LINK, chưa cài luật udev (README), hoặc ST-LINK Utility đang giữ kết nối |
| Không có icon, Repository trống | Chưa chạy `stm32-setup` |
