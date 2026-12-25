# ADR-004: Chip ảo thay cho board

- Ngày: 25/12/2026
- Trạng thái: áp dụng
- Người duyệt: chưa có, do Claude đề xuất khi viết code

## Bối cảnh

Lúc phát triển không có board, và người học cũng cần luyện khi không có board.

## Các cách đã cân nhắc

- Không làm gì: không kiểm thử được nạp và debug.
- QEMU: không có máy STM32F0, phải cài thêm.
- Tự viết bộ mô phỏng nhỏ.

## Quyết định

`sim.rs` mô phỏng nhân Cortex-M0, flash với FPEC, option bytes, RCC, GPIO, SysTick, TIM cơ bản và USART phát. Chỉ bật khi có `--chip-ao` hoặc `STM32_CHIP_AO=1`, và nhật ký ghi rõ đang dùng chip ảo.

## Hệ quả

Test tự động chạy được cả quá trình nạp và debug. Ngoại vi chưa mô phỏng (ADC, I2C, SPI, ngắt ngoài...) thì chỉ là ô nhớ. Chạy đúng trên chip ảo không thay cho thử trên chip thật.
