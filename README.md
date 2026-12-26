# co

Bộ công cụ học STM32F0: CoIDE, Hercules, ST-LINK Utility.

- **Windows**: tải `caidat.zip` (hoặc `caidat2.zip`) trong mục [Releases](https://github.com/huynhpham13790-rgb/co/releases), giải nén (Extract All) rồi nhấp đúp `CAIDAT.bat`.
- **Linux**: các chương trình được viết lại bằng Rust, giữ nguyên bố cục, menu, phím tắt và thông báo của bản Windows để luyện trước khi thi. Làm theo phần dưới.

## Cài trên Linux

Cần [Rust](https://rustup.rs) và `curl`.

```bash
git clone https://github.com/huynhpham13790-rgb/co && cd co
./install.sh --tai            # hoặc: ./install.sh đường/dẫn/caidat2.zip nếu đã tải sẵn
```

Script build, cài vào `~/.local/bin`, tạo icon trong menu ứng dụng, rồi lấy icon và thư viện ngoại vi từ bộ cài gốc. Cuối cùng nó in ra các lệnh cần quyền quản trị còn thiếu:

```bash
sudo apt install gcc-arm-none-eabi libnewlib-arm-none-eabi     # trình biên dịch cho CoIDE
sudo cp packaging/49-stlink.rules /etc/udev/rules.d/           # quyền dùng ST-LINK
sudo udevadm control --reload && sudo udevadm trigger
sudo usermod -aG dialout $USER                                 # quyền dùng cổng COM, đăng nhập lại
```

Gỡ: `./install.sh --go-bo`.

## Chạy

| Chương trình | Thay cho | Hướng dẫn |
|---|---|---|
| `coide` | CooCox CoIDE 1.7.8 | [docs/huong-dan-coide.md](docs/huong-dan-coide.md) |
| `stlink-utility` | STM32 ST-LINK Utility 4.1.0 | [docs/huong-dan-stlink.md](docs/huong-dan-stlink.md) |
| `ST-LINK_CLI` | ST-LINK_CLI 3.1.0 | [docs/huong-dan-stlink.md](docs/huong-dan-stlink.md) |
| `hercules` | Hercules SETUP utility 3.2.8 | [docs/huong-dan-hercules.md](docs/huong-dan-hercules.md) |

Chưa có board trong tay thì thêm `--chip-ao` vào `coide`, `stlink-utility` hoặc `ST-LINK_CLI`: chương trình dùng một STM32F051R8 giả lập, nạp và debug được như thật.

**Khác bản Windows ở đâu** được ghi đủ trong [docs/khac-biet.md](docs/khac-biet.md). Nên đọc trước khi đi thi.

## Tài liệu cho người sửa code

[docs/README.md](docs/README.md) là mục lục. `cargo test` sẽ báo lỗi nếu tài liệu không còn khớp với code.

## Bản quyền

Mã nguồn Rust: MIT. CoIDE, Hercules và ST-LINK Utility thuộc về CooCox, [HW group](https://www.HW-group.com) và STMicroelectronics; đây là bản viết lại để học tập, không phải sản phẩm của họ. Repo không chứa icon, thư viện hay mã của các hãng: `stm32-setup` lấy những thứ đó từ bộ cài trên máy của cậu.
