# Hướng dẫn cho agent

Bộ công cụ STM32 cho Linux, viết lại bằng Rust từ bản Windows (CoIDE, ST-LINK Utility, Hercules). Người dùng là sinh viên, thi trên bản Windows: **giống bản gốc quan trọng hơn đẹp hay tiện**.

Đọc trước khi sửa: [docs/module-map.md](docs/module-map.md) để tìm file, [docs/architecture.md](docs/architecture.md) để hiểu luồng, [docs/dev-book.md](docs/dev-book.md) để tránh bẫy cũ.

## Lệnh

```bash
cargo build --workspace
cargo test --workspace        # gồm kiểm tra tài liệu khớp code
cargo run -p coide -- --chip-ao
```

## Quy tắc

- Sửa code và tài liệu trong cùng commit. Thêm file `.rs` thì ghi vào module-map.md; đổi menu, nút, phím thì sửa huong-dan-*.md; khác bản Windows thì ghi vào khac-biet.md.
- Không đưa vào repo: icon, thư viện, file nhị phân, code dịch ngược của các hãng; ảnh chụp có tên người khác. Không đọc bảng `user` trong cơ sở dữ liệu của CoIDE.
- Không ghi thông báo "đã kiểm chứng với board" nếu chưa cắm board thật.
- Cảnh báo của trình biên dịch là lỗi trên CI.

## Dừng lại hỏi người dùng khi

- định cho phép RDP Level 2 hoặc thao tác khóa chip vĩnh viễn;
- đổi định dạng `.coproj` hoặc `index.json`;
- thêm phụ thuộc cần quyền quản trị khi cài;
- định đẩy lên `main` hoặc sửa bản phát hành.
