# Kiểm thử

## Tự động

```bash
cargo test --workspace                       # tất cả, gồm kiểm tra tài liệu
STM32_TOOLS_DATA=~/.local/share/stm32-tools cargo test -p coide -- --ignored
                                             # build test_chay_thu.c với thư viện thật, cần stm32-setup và gcc
```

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
| Hercules | Serial qua cặp pty, TCP client/server |

Chưa thử: Semihosting và Run to Line trên giao diện CoIDE, Automatic Mode với nhiều board, tab UDP của Hercules, các hộp chọn file.

## Kiểm tra tay với board

Chưa làm lần nào. Khi có board STM32F0 và ST-LINK:

1. `ST-LINK_CLI -List` thấy đầu dò. Không thấy: kiểm tra `packaging/49-stlink.rules`.
2. Trong CoIDE, tạo project STM32F051R8, tick GPIO, dán `test_chay_thu.c` vào `main.c`, bấm Build rồi Program Download. LED PC8 nháy.
3. Debug, đặt breakpoint trong `main`, bước vài dòng, xem GPIOC trong Peripherals.
4. ST-LINK Utility: Connect, Program & Verify, rồi so nhật ký với bản Windows từng dòng.
5. Hercules: nối USB-UART, gửi và nhận ở 9600.

Ghi kết quả vào bảng trên và xóa những mục đã kiểm chứng khỏi [khac-biet.md](khac-biet.md).

## So với bản gốc

Bản Windows chạy được trong Wine, trong container không có mạng, để chụp ảnh so sánh. Không đưa ảnh chụp có tên người dùng khác (trang Repository > Others) vào repo.
