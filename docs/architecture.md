# Kiến trúc

```
 hercules        stlink-utility + ST-LINK_CLI          coide
     │                   │        │                   │    │
     │                   │        └──── stm32-core ───┘    │ gọi arm-none-eabi-gcc
     └────── winkit ─────┴──────────────────┼──────────────┘
               │                     ┌──────┴──────┐
        dữ liệu người dùng        real.rs        sim.rs
        (icon, thư viện)     probe-rs hoặc     chip ảo
               ▲              stlink_v2.rs
          stm32-setup ◄── bộ cài gốc của người dùng
```

## Vẽ giao diện

Cửa sổ của Hercules và ST-LINK Utility được mô tả bằng JSON trong thư mục `layout/` của từng crate: loại control, tọa độ, nhãn. Các file này do `tools/extract_layout.py` đọc từ resource trong .exe gốc, nên vị trí từng nút đúng như bản Windows. `winkit::Form` vẽ chúng bằng egui và trả về danh sách sự kiện `Ev`; chương trình chỉ cần so mã control.

CoIDE là chương trình Eclipse, không có resource kiểu đó. Bố cục nằm trong code (`coide/src/ui.rs`, `config.rs`, `dialogs.rs`), số đo lấy từ ảnh chụp bản gốc.

Mỗi hộp thoại là một cửa sổ hệ điều hành (viewport của egui), kéo ra ngoài cửa sổ chính được. `wm.rs` khai với trình quản lý cửa sổ rằng hộp thoại thuộc cửa sổ nào để nó luôn nằm trên.

Chương trình luôn chạy qua X11, trên Wayland là qua XWayland, để desktop tự vẽ khung cửa sổ. Hộp chọn file (`winkit::FileDialog`) là chính chương trình đó chạy thêm một tiến trình với biến `STM32_HOP_FILE`; hàm gọi đứng chờ tới khi hộp đóng. Lý do của cả hai ở [ADR-008](decisions/ADR-008-x11-va-hop-chon-file.md).

## Luồng

Giao diện chạy ở luồng chính và không bao giờ chờ chip.

- ST-LINK Utility: `ops.rs` giữ một luồng và hàng đợi việc. Giao diện gửi một hàm vào, kết quả trả về bằng `Msg`.
- CoIDE: build, nạp, xóa chạy ở luồng tạm (`run.rs`), gửi trả hàm `Act` để chạy trên `App`. Phiên debug (`debug.rs`) có luồng riêng giữ kết nối; giao diện đọc bộ nhớ qua bộ đệm, phần chưa có thì hiện ở khung hình sau.
- Hercules: mỗi kết nối một luồng đọc và một luồng ghi trong `net.rs`.

Đừng gọi hàm khác của `egui::Context` bên trong `ctx.input(...)` hay `ctx.memory_mut(...)`: egui khóa không cho vào lại và chương trình sẽ treo.

## Nói chuyện với chip

`target.rs` định nghĩa những gì cần ở một chip (đọc, ghi, dừng, chạy, breakpoint, thanh ghi). `real.rs` làm bằng probe-rs, `stlink_v2.rs` làm bằng giao thức USB riêng khi firmware ST-LINK dưới J26 ([ADR-007](decisions/ADR-007-stlink-firmware-cu.md)), `sim.rs` làm bằng chip ảo. Trình tự flash của F0/F1/F3 nằm trong `flash.rs`, dùng chung cho chip ảo và `stlink_v2.rs`; option bytes thì cả ba dùng chung. `real.rs` nạp flash bằng thuật toán của probe-rs. Chip ảo không mô phỏng clock của DBGMCU, watchdog và việc mất đường SWD, nên sửa phần nạp thì phải chạy thêm test trên board.

Chip ảo được chọn khi có biến `STM32_CHIP_AO=1` hoặc tham số `--chip-ao`. Flash của nó lưu ở `chip-ao.bin` trong thư mục dữ liệu, nên nạp bằng CoIDE rồi mở ST-LINK Utility vẫn thấy.

## Build

`build.rs` dựng dòng lệnh từ `.coproj`, dịch những file đã đổi (xem file `.d`), rồi link và tạo .hex, .bin. Log in theo dạng Ant của CoIDE. Khi gcc từ đời 5 trở lên, hàm `compat` thêm cờ để giữ luật C của gcc 4.7.4 mà không in ra log ([ADR-005](decisions/ADR-005-gcc-doi-moi.md)).

## File và thư mục

| Chỗ | Nội dung |
|---|---|
| `~/.local/share/stm32-tools` | icon, thư viện, `index.json`, chip ảo. Đổi bằng `STM32_TOOLS_DATA` |
| `~/.config/stm32-tools` | cấu hình từng chương trình (JSON) |
| `~/CoIDE/workspace` | project CoIDE |
