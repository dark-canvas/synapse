use core::arch::asm;

// TODO: move these into an MSR constants file and share with the syscall module
const IA32_EFER	: u32 = 0xC0000080;

#[derive(Copy,Clone)]
pub enum CpuFeature {
    SMEP,
    SMAP,
    NoExecute,
}

pub fn supports(feature: CpuFeature) -> bool {
    let (leaf, sub_leaf, eax_match, ebx_match, ecx_match, edx_match) = 
        match(feature) {
            CpuFeature::SMEP => {
                (0x7, 0x0, None as Option<u32>, Some(1u32 << 7u32), None as Option<u32>, None)
            },
            CpuFeature::SMAP => {
                (0x7, 0x0, None, Some(1u32 << 20u32), None, None)
            }
            CpuFeature::NoExecute => {
                (0x80000001, 0x0, None, None, None, Some(1u32 << 20u32))
            }
        };
    let mut eax: u32 = leaf;
    let mut ebx: u32 = 0;
    let mut ecx: u32 = sub_leaf;
    let mut edx: u32 = 0;
    unsafe {
        asm!(
            "pushq %rbx",
            "cpuid",
            "movl %ebx, {ebx:e}",
            "popq %rbx",
            inout("eax") eax, inout("ecx") ecx,
            ebx = out(reg) ebx, out("edx") edx,
            options(nostack, att_syntax)
        );
    };

    let mut matched = false;
    for (register_match, register) in 
        [ (eax_match, eax), (ebx_match, ebx), (ecx_match, ecx), (edx_match, edx) ] {

        if let Some(pattern) = register_match {
            if (register & pattern) == 0 {
                return false;
            }
            matched = true;
        }
    }

    matched
}

pub fn enable(feature: CpuFeature) {
    match feature {
        CpuFeature::NoExecute => {
            enable_no_execute();
        },
        CpuFeature::SMAP => {
            enable_smap();
        },
        CpuFeature::SMEP => {
            enable_smep();
        }
    }
}

// There's no CPUID bit for this; write protect has existed since the 486
pub fn enable_write_protect() {
    unsafe {
        let mut cr0: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack, preserves_flags));
        cr0 |= 1 << 16;
        asm!("mov cr0, {}", in(reg) cr0, options(nomem, nostack, preserves_flags));
    }
}

fn enable_no_execute() {
    let mut efer = x86_64::registers::model_specific::Msr::new(IA32_EFER);
    unsafe {
        let mut value = efer.read();
        value |= 1 << 11; // set the NXE bit (TODO: make this a const somewhere)
        efer.write(value);
    }
}

// TODO: try on CPU/VM which supports SMAP (this is currently untested)
fn enable_smap() {
    unsafe {
        asm!(
            "movq %cr4, %rax",
            "orq %rax, 1 << 21",
            "movq %rax, %cr4",
            out("rax") _,
            options(att_syntax)
        )
    }
}

// TODO: try on CPU/VM which supports SMEP (this is currently untested)
fn enable_smep() {
    unsafe {
        asm!(
            "movq %cr4, %rax",
            "orq %rax, 1 << 20",
            "movq %rax, %cr4",
            out("rax") _,
            options(att_syntax)
        )
    }
}
