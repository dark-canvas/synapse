/// STAR: system target address register
/// Holds the segment selectors used when transitioning between user space (ring 3) 
/// and kernel space (ring 0) via the syscall and sysretq opcodes.
/// Layout:
///   • Bits 47–32: Kernel CS and SS selectors loaded on syscall
///   • Bits 63–48: User CS and SS selectors loaded on sysretq (auto adjusted with RPL 3).
///   • Bits 31–0:  Legacy target EIP for 32-bit syscall/sysenter (ignored)
pub const STAR : u32 = 0xC0000081;

/// LSTAR: Long mode system target address register 
/// Holds the 64-bit address of the long-mode syscall handler
pub const LSTAR : u32 = 0xC0000082; 

/// CSTAR: Compatability mode system target address register
/// Holds the 64-bit address of the handler for 32-bit compatibility mode syscalls
/// This is unused
pub const CSTAR : u32 = 0xC0000083;

/// SFMASK: Syscall flag mask
/// Layout:
///   • Bits 63-32: Must be 0
///   • Bits 31-0:  The SYSCALL flag mask.
///                 If a bit in this is set, the corresponding bit in rflags is cleared.
pub const SFMASK : u32 = 0xC0000084; 

/// IA32_EFER: Extended Feature Enable Register
/// The IA32 prefix is a misnomer.  The register predates long mode and so keeps the same 
/// name, but is extended to support long-mode syscalls.
/// Layout:
///   • Bit 0:  SCE (System Call Extensions):
///             Set to 1 to enable the syscall/sysret instructions in long mode.
///   • Bit 8:  LME (Long Mode Enable): 
///             Set by the OS during boot to request entry into IA-32e (long) mode.
///             Long mode becomes active once paging (CR0.PG) is also enabled.
///   • Bit 10: LMA (Long Mode Active): 
///             A read-only status bit set automatically by the CPU when both 
///             IA32_EFER.LME and CR0.PG are 1, confirming the processor is running in long mode.
///   • Bit 11: NXE (No-Execute Enable): 
///             Enables bit 63 (the XD/NX bit) in 64-bit page-table entries, allowing the 
///             kernel to mark data pages (like the stack and heap) as non-executable.
///   • Bit 12: SVME (Secure Virtual Machine Enable): 
///             Used on AMD processors to enable AMD-V hardware virtualization in long mode 
///             (reserved on Intel).
///   • Bit 13: LMSLE (Long Mode Segment Limit Enable): 
///             Used on older AMD64 CPUs to enforce segment limit checks in 64-bit mode 
///             (deprecated/reserved on modern CPUs).
///   • Bit 14: FFXSR (Fast fxsave/fxstor): 
///             Used on AMD processors to skip saving/restoring XMM registers during fxsave/fxstor 
///             in CPL 0.
/// REVISIT: This technically isn't syscall specific, and possibly belongs in a cpu::constants, 
///          or cpu::registers module instead (this is also used in the SMP trampoline, also 
///          it's hard-coded into the assembly)
pub const IA32_EFER	: u32 = 0xC0000080;
