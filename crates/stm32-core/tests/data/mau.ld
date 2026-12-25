ENTRY(Reset_Handler)
MEMORY { rom (rx) : ORIGIN = 0x08000000, LENGTH = 64K  ram (rwx) : ORIGIN = 0x20000000, LENGTH = 8K }
SECTIONS {
  .text : { KEEP(*(.isr)) *(.text*) *(.rodata*) . = ALIGN(4); } > rom
  _sidata = .;
  .data : { _sdata = .; *(.data*) . = ALIGN(4); _edata = .; } > ram AT > rom
  .bss : { _sbss = .; *(.bss*) . = ALIGN(4); _ebss = .; } > ram
}
