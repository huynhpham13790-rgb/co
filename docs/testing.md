# Kiểm thử

## Tự động

```bash
cargo test --workspace                       # tất cả, gồm kiểm tra tài liệu
STM32_TOOLS_DATA=~/.local/share/stm32-tools cargo test -p coide -- --ignored
                                             # build test_chay_thu.c với thư viện thật, cần stm32-setup và gcc
```

Có board STM32F0 thì chạy thêm, và bắt buộc khi sửa `stlink_v2.rs` hoặc `flash.rs`:

```bash
cargo test -p stm32-core --test board -- --ignored --nocapture
```

Test này xóa và ghi kín flash, đổi hai byte Data của option bytes, rồi trả lại nội dung cũ. Bản sao flash nằm trong thư mục tạm cho tới khi trả lại xong; đường dẫn được in ra ở đầu. Đừng rút board lúc đang chạy.

`builds_and_rebuilds_only_what_changed` bỏ qua nếu máy không có `arm-none-eabi-gcc`. Gcc nằm ngoài `PATH` thì đặt `GCC_HOME` là thư mục chứa nó. CI (`.github/workflows/ci.yml`) có cài gcc nên luôn chạy test này.

Chip ảo cho phép thử nạp và debug mà không cần board: `crates/stm32-core/tests/debug.rs` nạp `mau.elf` rồi dừng, đọc biến, chạy tiếp. Khi sửa `mau.c` phải tạo lại `mau.elf` trong `crates/stm32-core/tests/data/`:

```bash
arm-none-eabi-gcc -mcpu=cortex-m0 -mthumb -g -O0 -std=gnu90 -ffunction-sections -nostartfiles -nostdlib \
  -Wl,--gc-sections -T mau.ld mau.c -o mau.elf -lgcc
```

## Kiểm tra tay với chip ảo

Đã làm ngày 25/12/2026, trên Xvfb:

| Phần | Đã thử |
|---|---|
| CoIDE soạn thảo | New Project, tick GPIO kéo theo RCC và CMSIS, tô màu, Outline, gợi ý, tìm, hoàn tác, hỏi lưu khi đóng tab |
| CoIDE Configuration | bảy tab, so ảnh với bản gốc |
| CoIDE nạp | Build, Program Download, Flash Erase |
| CoIDE debug | dừng ở main, Step Into/Over/Return, breakpoint, Suspend, Reset, sửa biến, Expressions, Registers, Peripherals, Memory, Disassembly |
| ST-LINK Utility | kết nối, nạp và kiểm tra, xóa chip, so sánh, tìm, sửa ô nhớ, LiveUpdate, Option Bytes |
| Hercules | Serial qua cặp pty, TCP client/server, UDP |

Chưa thử: Automatic Mode với nhiều board, các hộp chọn file.

## Kiểm tra tay với board

Đã làm ngày 25/12/2026, một board STM32F051R8, ST-LINK/V2 firmware V2J25S0, gcc 14.2, giao diện chạy trên Xvfb:

| Phần | Kết quả |
|---|---|
| `board.rs` | qua: kết nối ba kiểu, RAM, ghi kín 64 KB (khoảng 5 giây), xóa trang, sửa tại chỗ, 4 breakpoint, 300 lệnh bước khớp chip ảo, option bytes, 5 kHz, watchdog đang chạy |
| CoIDE | Build, Program Download, Flash Erase; debug: dừng ở main, Step Into/Over/Return, breakpoint, Run, Suspend, Reset, Run to Line, Registers, Peripherals GPIOC, Semihosting, Step Over qua dòng chờ ngắt TIM3, Terminate |
| ST-LINK Utility | Connect, Program && Verify, Compare, MCU Core, Option Bytes, LiveUpdate, Erase Chip, Disconnect, đóng cửa sổ khi đang kết nối, báo đầu dò đang bận |
| ST-LINK_CLI | `-List`, `-c`, `-r32`, `-w32`, `-P`, `-V`, `-Dump`, `-CmpFile`, `-OB`, `-rOB`, `-ME`, `-Rst`, `-SCore`, `-TVolt` |
| Hercules | chưa, vì board không có cổng COM |

Còn phải làm: Hercules với USB-UART ở 9600, ST-LINK firmware từ J26, so nhật ký với bản Windows từng dòng.

Với board khác thì làm lại theo thứ tự:

1. `ST-LINK_CLI -List` thấy đầu dò. Không thấy: kiểm tra `packaging/49-stlink.rules`.
2. Sao lưu chương trình đang có: `ST-LINK_CLI -c SWD HOTPLUG -Dump 0x08000000 0x10000 cu.bin`.
3. Trong CoIDE, tạo project STM32F051R8, tick GPIO, dán `test_chay_thu.c` vào `main.c`, bấm Build rồi Program Download.
4. Debug, đặt breakpoint trong `main`, bước vài dòng, xem GPIOC trong Peripherals.
5. ST-LINK Utility: Connect, Program && Verify, rồi so nhật ký với bản Windows từng dòng.
6. Hercules: nối USB-UART, gửi và nhận ở 9600.

Ghi kết quả vào bảng trên và cập nhật [khac-biet.md](khac-biet.md).

## So với bản gốc

Bản Windows chạy được trong Wine, trong container không có mạng, để chụp ảnh so sánh. Không đưa ảnh chụp có tên người dùng khác (trang Repository > Others) vào repo.
