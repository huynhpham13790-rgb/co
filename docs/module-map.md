# Bản đồ module

Đường dẫn tính từ `crates/`. Mọi file `.rs` phải có ở đây, test sẽ nhắc nếu thiếu.

## winkit — control kiểu Windows

| File | Việc |
|---|---|
| `winkit/src/lib.rs` | mở cửa sổ, nạp font, mở liên kết ngoài |
| `winkit/src/form.rs` | đọc layout JSON, giữ trạng thái và vẽ từng control đúng tọa độ gốc |
| `winkit/src/skin.rs` | hai kiểu vẽ: Windows 10 và Classic |
| `winkit/src/dialog.rs` | hộp thoại và hộp thông báo, mỗi hộp là một cửa sổ |
| `winkit/src/menu.rs` | thanh menu, menu chuột phải |
| `winkit/src/scroll.rs` | thanh cuộn cho các bảng tự vẽ |
| `winkit/src/ime.rs` | giữ đúng thứ tự giữa chữ của bộ gõ tiếng Việt với phím và chuột |
| `winkit/src/files.rs` | hộp Open, Save As, chọn thư mục kiểu Windows, chạy ở tiến trình con |
| `winkit/src/wm.rs` | nói với trình quản lý cửa sổ (X11): hộp thoại thuộc cửa sổ nào, lấy bàn phím |
| `winkit/src/assets.rs` | thư mục dữ liệu, cấu hình, icon |
| `winkit/tests/docs.rs` | kiểm tra tài liệu khớp với code |

## hercules

| File | Việc |
|---|---|
| `hercules/src/main.rs` | cửa sổ chính, bảy tab, menu, lưu cấu hình |
| `hercules/src/codec.rs` | cú pháp chuỗi gửi, cách hiện ký tự, lọc NVT |
| `hercules/src/net.rs` | cổng nối tiếp, TCP, UDP: luồng đọc và luồng ghi riêng; mạng của máy |

## stm32-core — lõi dùng chung

| File | Việc |
|---|---|
| `stm32-core/src/lib.rs` | khai báo module |
| `stm32-core/src/target.rs` | giao diện chung cho chip thật và chip ảo; nạp, xóa, kiểm tra |
| `stm32-core/src/real.rs` | tìm ST-LINK, chọn driver; chip thật bằng probe-rs |
| `stm32-core/src/stlink_v2.rs` | chip thật qua ST-LINK/V2 firmware J15 tới J25, giao thức USB riêng |
| `stm32-core/src/sim.rs` | chip ảo STM32F051R8 |
| `stm32-core/src/flash.rs` | flash và option bytes qua thanh ghi FPEC |
| `stm32-core/src/device.rs` | bảng Device ID, tên chip, kích thước trang |
| `stm32-core/src/image.rs` | đọc, ghi .bin .hex .s19 .elf |
| `stm32-core/src/dwarf.rs` | thông tin debug: dòng lệnh, biến, kiểu, chồng hàm, tính biểu thức C |
| `stm32-core/tests/debug.rs` | nạp chương trình mẫu vào chip ảo rồi debug |
| `stm32-core/tests/board.rs` | kiểm tra toàn bộ trên board thật, chỉ chạy khi gọi rõ |

## stlink-utility

| File | Việc |
|---|---|
| `stlink-utility/src/main.rs` | cửa sổ chính, menu, tab, nhật ký |
| `stlink-utility/src/dialogs.rs` | mọi hộp thoại: Program, Option Bytes, Settings, MCU Core... |
| `stlink-utility/src/grid.rs` | bảng xem và sửa bộ nhớ |
| `stlink-utility/src/ops.rs` | luồng làm việc với chip |
| `stlink-utility/src/bin/ST-LINK_CLI.rs` | chương trình dòng lệnh |

## coide

| File | Việc |
|---|---|
| `coide/src/main.rs` | cửa sổ, bố cục, menu, thanh công cụ, phím tắt, bảng lệnh `cmd` |
| `coide/src/ui.rs` | nhóm tab kiểu Eclipse, nút, cây, vách ngăn |
| `coide/src/views.rs` | welcome, Repository, Project, Components, Help, Outline, Console, Search |
| `coide/src/editor.rs` | ô soạn thảo |
| `coide/src/text.rs` | bộ đệm văn bản, hoàn tác, tìm kiếm |
| `coide/src/lex.rs` | tách từ C, tô màu, Outline, gợi ý |
| `coide/src/config.rs` | trang Configuration, cây chọn chip |
| `coide/src/dialogs.rs` | New Project, Preferences, Find/Replace và các hộp nhỏ |
| `coide/src/model.rs` | project `.coproj`, kho component |
| `coide/src/xml.rs` | cây XML giữ nguyên phần tử lạ |
| `coide/src/build.rs` | gọi gcc, dịch lại phần đã đổi, log kiểu Ant |
| `coide/src/run.rs` | nối giao diện với build, nạp, xóa, debug |
| `coide/src/debug.rs` | phiên debug trên luồng riêng |
| `coide/src/dbgui.rs` | các khung khi debug |
| `coide/src/tests.rs` | test project, component, build, và chạy cả chương trình không mở cửa sổ |

## stm32-setup — nhập dữ liệu từ bộ cài gốc

| File | Việc |
|---|---|
| `stm32-setup/src/main.rs` | giải nén bộ cài, chép icon và thư viện |
| `stm32-setup/src/db.rs` | đổi cơ sở dữ liệu CoIDE thành index.json |
| `stm32-setup/src/pe.rs` | đọc resource trong file .exe |

## Ngoài crates

| File | Việc |
|---|---|
| `../install.sh` | build và cài cho người dùng hiện tại |
| `../packaging/49-stlink.rules` | quyền USB cho ST-LINK |
| `../tools/extract_layout.py` | trích tọa độ và nhãn control từ .exe ra layout JSON |
| `../test_chay_thu.c` | chương trình thử board, cũng là đầu vào của test build |
