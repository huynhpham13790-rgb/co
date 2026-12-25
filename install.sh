#!/usr/bin/env bash
# Build và cài bộ công cụ STM32 cho người dùng hiện tại (không cần sudo).
#   ./install.sh [caidat2.zip | thư mục đã giải nén]   dùng bộ cài đã tải sẵn
#   ./install.sh --tai                                 tải bộ cài từ trang release (khoảng 600 MB)
#   ./install.sh --go-bo                               gỡ chương trình (giữ lại dữ liệu và cấu hình)
set -euo pipefail
cd "$(dirname "$0")"

BIN="${XDG_BIN_HOME:-$HOME/.local/bin}"
SHARE="${XDG_DATA_HOME:-$HOME/.local/share}"
DATA="${STM32_TOOLS_DATA:-$SHARE/stm32-tools}"
APPS="$SHARE/applications"
PROGRAMS=(coide hercules stlink-utility ST-LINK_CLI stm32-setup)

if [[ "${1:-}" == "--go-bo" ]]; then
    for p in "${PROGRAMS[@]}"; do rm -f "$BIN/$p"; done
    rm -f "$APPS"/stm32-{coide,hercules,stlink-utility}.desktop
    echo "Đã gỡ. Dữ liệu còn ở $DATA, cấu hình còn ở ${XDG_CONFIG_HOME:-$HOME/.config}/stm32-tools."
    exit 0
fi

CARGO="$(command -v cargo || true)"
[[ -z "$CARGO" && -x "$HOME/.cargo/bin/cargo" ]] && CARGO="$HOME/.cargo/bin/cargo"
if [[ -z "$CARGO" ]]; then
    echo "Chưa có Rust. Cài theo hướng dẫn ở https://rustup.rs rồi chạy lại." >&2
    exit 1
fi

echo "== Build"
"$CARGO" build --release --locked
mkdir -p "$BIN" "$APPS"
for p in "${PROGRAMS[@]}"; do install -m 755 "target/release/$p" "$BIN/$p"; done

if [[ -n "${1:-}" ]]; then
    echo "== Nhập icon và thư viện từ bộ cài gốc"
    "$BIN/stm32-setup" "$1"
elif [[ ! -f "$DATA/coide/index.json" ]]; then
    echo
    echo "Chưa có dữ liệu của CoIDE (thư viện, danh sách chip, icon). Chạy một trong hai lệnh:"
    echo "  $BIN/stm32-setup caidat2.zip"
    echo "  $BIN/stm32-setup --tai"
fi

desktop() { # tên file, tên hiện, chương trình, mô tả, tham số
    cat > "$APPS/stm32-$1.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=$2
Comment=$4
Exec="$BIN/$3"$5
Icon=$DATA/icons/$1/app.png
Terminal=false
StartupWMClass=$1
Categories=Development;Electronics;
EOF
}
desktop coide "CooCox CoIDE" coide "Soạn thảo, build và debug STM32" " %f"
desktop hercules "Hercules SETUP utility" hercules "Cổng nối tiếp, TCP và UDP" ""
desktop stlink-utility "STM32 ST-LINK Utility" stlink-utility "Nạp và xem bộ nhớ STM32" " %f"

echo
echo "== Đã cài vào $BIN"
case ":$PATH:" in *":$BIN:"*) ;; *) echo "Thêm $BIN vào PATH để gọi được từ terminal." ;; esac

todo=()
command -v arm-none-eabi-gcc > /dev/null || todo+=("sudo apt install gcc-arm-none-eabi libnewlib-arm-none-eabi      # trình biên dịch cho CoIDE")
[[ -f /etc/udev/rules.d/49-stlink.rules ]] || todo+=("sudo cp packaging/49-stlink.rules /etc/udev/rules.d/ && sudo udevadm control --reload && sudo udevadm trigger      # quyền dùng ST-LINK")
id -nG "$USER" | grep -qw dialout || todo+=("sudo usermod -aG dialout $USER      # quyền dùng cổng COM, đăng nhập lại mới có tác dụng")
if (( ${#todo[@]} )); then
    echo "Còn các lệnh cần quyền quản trị, cậu tự chạy nhé:"
    printf '  %s\n' "${todo[@]}"
fi
# đã có trong danh sách nhóm nhưng phiên đang mở chưa nhận
if id -nG "$USER" | grep -qw dialout && ! id -nG | grep -qw dialout; then
    echo "Đăng xuất rồi đăng nhập lại để Hercules mở được cổng COM."
fi
