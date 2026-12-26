SECTIONS {
    . = 0xFFFFFF8000000000;
    __kernel_text_start = .;
    .text :
    {
        *(.text .text.*)
    }
    . = ALIGN(0x1000);
    __kernel_text_end = .;

    __kernel_data_start = .;
    .data :
    {
        *(.data .data.*)
        *(.rodata .rodata.*)
        *(.trampoline)
    }
    . = ALIGN(0x1000);
    __kernel_data_end = .;

    __kernel_bss_start = .;
    .bss :
    {
        *(.common)
        *(.bss)
    }
    . = ALIGN(0x1000);
    __kernel_bss_end = .;
}
