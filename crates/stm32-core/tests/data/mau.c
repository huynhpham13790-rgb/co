/* Chương trình mẫu cho bài kiểm tra: biên dịch bằng lệnh ghi trong docs/testing.md */
typedef unsigned int uint32_t;
typedef unsigned char uint8_t;
#define RCC_AHBENR (*(volatile uint32_t *)0x40021014)
#define GPIOC_MODER (*(volatile uint32_t *)0x48000800)
#define GPIOC_BSRR (*(volatile uint32_t *)0x48000818)

enum Mau { DO, XANH = 5, VANG };
typedef struct { uint8_t a; int b; enum Mau c; uint32_t p : 3; uint32_t q : 5; } Goi;

extern uint32_t _sdata, _edata, _sidata, _sbss, _ebss;
Goi goi = { 'A', -7, XANH, 5, 17 };
int mang[4] = { 1, 2, 3, 4 };
char ten[8] = "xin";
float thuc = 1.5f;
volatile int dem;

int cong(int x, int y) {
    int tong = x + y;
    return tong;
}

int tinh(Goi *g) {
    int i, kq = 0;
    for (i = 0; i < 4; i++) {
        kq = cong(kq, mang[i]);
    }
    kq += g->b;
    return kq;
}

int main(void) {
    int kq;
    RCC_AHBENR |= 1 << 19;
    GPIOC_MODER |= 1 << 16;
    while (1) {
        kq = tinh(&goi);
        dem += kq;
        GPIOC_BSRR = 1 << 8;
    }
}

void Reset_Handler(void) {
    uint32_t *s = &_sidata, *d = &_sdata;
    while (d < &_edata) *d++ = *s++;
    for (d = &_sbss; d < &_ebss; ) *d++ = 0;
    main();
}
__attribute__((section(".isr"))) void *const bang[] = { (void *)0x20002000, Reset_Handler };
