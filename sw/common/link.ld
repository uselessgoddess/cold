/* link.ld -- everything lives in one flat window starting at the boot address.
 *
 * The heap and the stack are carved out of the image *after* .bss instead of
 * being pinned to the top of memory, so the simulated memory window can be any
 * size at all and a program only ever touches the pages it really uses. */
OUTPUT_ARCH(riscv)
ENTRY(_start)

__stack_size = DEFINED(__stack_size) ? __stack_size : 64K;
__heap_size  = DEFINED(__heap_size)  ? __heap_size  : 1M;

MEMORY {
  ram (rwxa) : ORIGIN = 0x80000000, LENGTH = 0x0F000000
}

SECTIONS {
  .text : {
    KEEP(*(.text.init))
    *(.text .text.*)
  } > ram

  .rodata : {
    . = ALIGN(8);
    *(.rodata .rodata.* .srodata .srodata.*)
  } > ram

  .data : {
    . = ALIGN(8);
    *(.data .data.*)
    . = ALIGN(8);
    PROVIDE(__global_pointer$ = . + 0x800);
    *(.sdata .sdata.* .sdata2 .sdata2.*)
  } > ram

  .bss (NOLOAD) : {
    . = ALIGN(8);
    __bss_start = .;
    *(.sbss .sbss.* .gnu.linkonce.sb.*)
    *(.bss .bss.*)
    *(COMMON)
    . = ALIGN(8);
    __bss_end = .;
  } > ram

  .heap (NOLOAD) : {
    . = ALIGN(16);
    __heap_start = .;
    . += __heap_size;
    __heap_end = .;
  } > ram

  .stack (NOLOAD) : {
    . = ALIGN(16);
    __stack_bottom = .;
    . += __stack_size;
    __stack_top = .;
  } > ram

  __image_end = .;

  /DISCARD/ : { *(.comment) *(.note.*) *(.riscv.attributes) }
}
