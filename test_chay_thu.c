/*
 * Code chay thu - STM32F0 (dan toan bo vao main.c)
 * PC8      : nhap nhay lien tuc (chip dang chay)
 * PA4 = 1  : PC9 sang
 * PC0 0->1 : ngat EXTI0, PC8 nhay nhanh 5 lan
 */
#include "stm32f0xx.h"

void Delay(volatile uint32_t t)
{
    while (t--);
}

void config_GPIO(void)
{
    RCC->AHBENR |= (1u << 17) | (1u << 19);                        /* clock GPIOA, GPIOC */

    GPIOC->MODER = (GPIOC->MODER & ~0x000F0000) | 0x00050000;      /* PC8, PC9 output */
    GPIOA->MODER &= ~0x00000300;                                   /* PA4 input */
    GPIOA->PUPDR = (GPIOA->PUPDR & ~0x00000300) | 0x00000200;      /* PA4 pull-down */
    GPIOC->MODER &= ~0x00000003;                                   /* PC0 input */
    GPIOC->PUPDR = (GPIOC->PUPDR & ~0x00000003) | 0x00000002;      /* PC0 pull-down */
}

void config_EXTI0(void)
{
    RCC->APB2ENR |= 0x00000001;                                    /* clock SYSCFG */
    SYSCFG->EXTICR[0] = (SYSCFG->EXTICR[0] & ~0x0000000F) | 0x00000002;  /* EXTI0 = PC0 */
    EXTI->IMR  |= 0x00000001;
    EXTI->RTSR |= 0x00000001;                                      /* canh len */
    NVIC_SetPriority(EXTI0_1_IRQn, 2);
    NVIC_EnableIRQ(EXTI0_1_IRQn);
}

void EXTI0_1_IRQHandler(void)
{
    int i;

    if (EXTI->PR & 0x00000001)
    {
        for (i = 0; i < 10; i++)
        {
            GPIOC->ODR ^= (1u << 8);
            Delay(50000);
        }
        EXTI->PR = 0x00000001;                                     /* xoa co ngat */
    }
}

int main(void)
{
    config_GPIO();
    config_EXTI0();

    while (1)
    {
        GPIOC->ODR ^= (1u << 8);

        if (GPIOA->IDR & (1u << 4))
            GPIOC->BSRR = (1u << 9);                               /* PC9 sang */
        else
            GPIOC->BRR = (1u << 9);                                /* PC9 tat */

        Delay(200000);
    }
}
