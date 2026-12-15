
use x86_64::registers::model_specific::ApicBaseFlags;
use x86_64::structures::paging::PageTableFlags;
use satus_struct::config::Config;
use acpi::sdt::madt::{Madt, MadtEntry};
use core::pin::Pin;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use crate::Address;
use crate::arch::x86_64::pager::{KERNEL_ADDRESS_SPACE, PHYSICAL_OFFSET};
use crate::arch::x86_64::pager::set_mmio;
use crate::arch::x86_64::pit::timer_delay;
use crate::arch::x86_64::{X86_PAGER, cpu};
use crate::pager::{Pager, PhysicalAddress};
use crate::pager::VirtualAddress;
use crate::arch::x86_64::pager::PageType;
use crate::arch::x86_64::util::registers::get_cr3;
use crate::arch::x86_64::init_core;
use crate::types::CpuId;
use super::acpi_handler::SynapseAcpiHandler;
use super::trampoline::Trampoline;
use super::cpu_state::State;
use super::cpu_state::CpuState;
use super::cpu_stack::CpuStack;
use super::per_cpu_data;

pub static SMP_INITIALIZED: AtomicBool = AtomicBool::new( false );

pub fn kernel_ap_entry() {
    let cpu_state = unsafe { CpuState::get_local_cpu_state() };
    cpu_state.state = State::Initializing;

    // wait until SMP_INITIALIZED is set, which means all CPUs have started up and 
    // also indicated that they're (at least) in the Initializing state.  This also 
    // means that all SMP-aware funcamentals should be functional.
    while !SMP_INITIALIZED.load(Ordering::Relaxed) {
        core::hint::spin_loop();
    }

    println!("CPU {} initializing", cpu_state.get_cpu_id());
    init_core(cpu_state.get_cpu_id(), &cpu_state.get_bootloader_config());

    // loop forever...
    loop {
        core::hint::spin_loop();
    }
}

// REVISIT: a lot of this function (and others here) are very apic/x2apic related and, debateably, 
// should to contained within an apic/x2apic module and exposed to, and used by, this module.
// There's a lot of overlap between apic and smp which may deserve some refactoring once I get a 
// better idea of where the separation should be.
pub fn init(config: &Config) {

    let cpu_config = &mut config.get_cpu_config();
    println!("Bootloader reports {} CPUs", cpu_config.get_num_cpus());

    // allocate a CpuState for this CPU (the BSP), as set it into the gsbase register
    // Also enable fsgs base registers in cr4 (bit 16)
    // the APs will have theirs allocated and set in GS via the trampoline
    let bspCpuState = CpuState::get(0);
    bspCpuState.state = State::Initializing;
    bspCpuState.config = config.get_page_ptr();
    unsafe {
        core::arch::asm!(
            "movq {}, %rdx",             // full 64-bit CpuState pointer needs to be split...
            "movl $0xc0000101, %ecx",    // IA32_GS_BASE (active gs base)
            "mov %edx, %eax",            // lower 32-bits to eax
            "shrq $32, %rdx",            // upper 32-bits in edx
            "wrmsr",
            // enable fs/gs base registers
            "movq %cr4, %rax",
            "orq $0x10000, %rax",        // Set bit 16 (FSGSBASE)
            "movq %rax, %cr4",            
            in(reg) bspCpuState,
            out("rax") _, out("rdx") _, out("rcx") _,
            options(nostack, att_syntax)
        );
    }

    let handler = SynapseAcpiHandler{};
    let acpi_tables = unsafe { acpi::AcpiTables::from_rsdp(handler, cpu_config.rsdp_address as usize).unwrap() };

    let madt_mapping = match acpi_tables.find_table::<Madt>() {
        Some(mapping) => mapping,
        None => panic!("System does not contain a Multiple APIC Description Table (MADT)!"),
    };

    // get a pinned reference to the madt table so we can iterate the local apic addresses
    let madt_ref = unsafe { madt_mapping.virtual_start.as_ref() };
    let madt = unsafe { Pin::new_unchecked(madt_ref) };

    // TODO: write this into cpu_config
    let mut lapic_physical_address: Address = madt.local_apic_address.into();
    println!("Local APIC base address: {:#X}", lapic_physical_address);

    let mmio_result = set_mmio(&KERNEL_ADDRESS_SPACE.get().unwrap(), VirtualAddress(lapic_physical_address + PHYSICAL_OFFSET));
    println!("MMIO result {}", mmio_result);

    // Not sure if we really need to do this, but... 
    // Try to enable APIC and X2APIC here
    unsafe {
        core::arch::asm!(
            "mov $0x1B, %ecx",
            "rdmsr",
            "or $0xC00, %eax",     /* Set bit 11 (APIC Enable), bit 10 (x2apic enable) */
            "wrmsr",
            options(nostack, preserves_flags, att_syntax)
        );
    }

    // Create our trampoline to take the APs from real mode to long mode
    let trampoline = Trampoline::new(
        cpu_config.trampoline_address,
        get_cr3(),
        kernel_ap_entry,
    );

    // TODO: move this into the trampoline struct itself?
    // And identity map it (it must be within the 1st MB such that it's reachable in 16-bit real mode)
    
    // Anything allocated by the bootloader was considered static, and 
    // assumed to be allocated forever... we will actually free the tramponline 
    // when done with it, though, so we need to first account for it in 
    // the pager...
    // TODO: We should just allocate the trampoline in the kernel, possibly by some lambda 
    // to set properties:
    //   pager.allocate_4kb_if( |phys| { phys < 1*1024*1024 } )
    // Using the UEFI firmware is convenient, but it also leaves the page tables used to map 
    // it as statically allocated which we'd like to avoid:
    //
    // (gdb) print_address_indices_mirror 0x9f000
    // 0x9f000 -> 0, 0, 0, 159
    // entry = 0x7fef5027 addr = 0x7fef5000 flags = 0x27 ( P RW U A )
    // entry = 0x7fef4027 addr = 0x7fef4000 flags = 0x27 ( P RW U A )
    // entry = 0x7fef3027 addr = 0x7fef3000 flags = 0x27 ( P RW U A )
    // entry = 0x0 addr = 0x0 flags = 0x0 ( )
    let pager = X86_PAGER.get().unwrap();
    pager.mark_4kb_allocated(PhysicalAddress(cpu_config.trampoline_address));
    let _ = pager.map_physical_to_virtual(
        &pager.kernel_address_space(),
        PhysicalAddress(cpu_config.trampoline_address),
        VirtualAddress(cpu_config.trampoline_address),
        PageType::Page4KB,
        // The trampoline doesn't need to be user-accessible
        // This is only done to facilitate the syscall test for now (because 
        // the full path to 0x400000 needs to be user accessible)
        // Alternatively, the trampoline can be unmapped after used (probably should be)
        PageTableFlags::WRITABLE | PageTableFlags::USER_ACCESSIBLE,
    );

    // Record apic_id per CPU
    for entry in madt.entries() {
        let mut local_apid_id: Option<u32> = None;

        match entry {
            // Type 0: Processor Local APIC (Standard 32-bit APIC systems)
            MadtEntry::LocalApic(lapic) => {
                // Always check the flags to make sure the processor is enabled or online-capable
                // Bit 0 = Enabled, Bit 1 = Online Capable
                let is_enabled = (lapic.flags & 0x1) != 0;
                let is_online_capable = (lapic.flags & 0x2) != 0;

                if is_enabled || is_online_capable {
                    println!(
                        "Found CPU -> Processor ID: {}, Local APIC ID: {}",
                        lapic.processor_id,
                        lapic.apic_id
                    );
                }
                local_apid_id = Some(lapic.apic_id as u32);
            }

            // Type 1: I/O APIC (TODO: store this to allow assigning interrupts to CPUs?)
            MadtEntry::IoApic(_io_apic) => {
                // ...
            }

            // Type 5: Local APIC Address Override
            MadtEntry::LocalApicAddressOverride(override_addr) => {
                let local_apic_address = override_addr.local_apic_address; // copy from packed/unaligned struct
                println!("Overriding Local APIC address to: {:#X}", local_apic_address);
                lapic_physical_address = local_apic_address;
            }

            // Type 9: Processor Local x2APIC (Modern 64-bit systems with >255 processors)
            MadtEntry::LocalX2Apic(x2apic) => {
                let is_enabled = (x2apic.flags & 0x1) != 0;
                let is_online_capable = (x2apic.flags & 0x2) != 0;
                let processor_uid = x2apic.processor_uid;
                let x2apic_id = x2apic.x2apic_id;

                if is_enabled || is_online_capable {
                    println!(
                        "Found modern x2APIC CPU -> ACPI Processor UID: {}, x2APIC ID: {}",
                        processor_uid,
                        x2apic_id
                    );
                }
                local_apid_id = Some(x2apic_id);
            }

            // Ignore other entries (like NMI sources or Interrupt Source Overrides) for now
            _ => {}
        }

        if let Some(apic_id) = local_apid_id {
            let cpu_index = apic_id as usize;
            /* TODO
            // Store the APIC ID in the per_cpu_config for this CPU
            if cpu_index < per_cpu_config.len() {
                per_cpu_config[cpu_index].apic_id = apic_id;
            } else {
                println!("Warning: APIC ID {} exceeds the number of CPUs in the configuration", apic_id);
            }
            */
            unsafe {
                startup_ap(
                    apic_id, 
                    config,
                    lapic_physical_address + PHYSICAL_OFFSET, 
                    &trampoline);
            }
        }
    }

    bspCpuState.wait_for_others();

    SMP_INITIALIZED.store(true, Ordering::Relaxed);
}

unsafe fn startup_ap(
    apic_id: u32, 
    config: &Config,
    local_apic_base: Address,
    trampoline: &Trampoline) {

    // Skip the first one because we're already running (BSP)
    // Trying to start the CPU we're already running on can/will cause a fault. 
    if apic_id == 0 {
        return;
    }
    
    println!("Starting up AP with Local APIC ID: {}", apic_id);

    // Ensure apic is "Software enabled"
    let svr = local_apic_base + 0x0F0;
    let current_svr = unsafe { read_volatile(svr as *const u32) };
    // Bit 8 is Software Enable. Usually paired with a spurious vector (e.g., 0xFF)
    unsafe { write_volatile(svr as *mut u32, current_svr | (1 << 8) | 0xFF); }

    // TODO: REVISIT: this is a simple array allocated by the bootloader because it was 
    // easy to do so, but it differs in size and relative location compared to the BSP 
    // stack; probably there needs to be a unified strategy so that the AP stacks are comparatively 
    // similar to the BSP stack
    // This is also providing the top of the stack which is technically wrong.
    //let stack_pointer = per_cpu_config.stack.as_ptr() as Address;
    //X86_PAGER.get().unwrap().show_address_debug(VirtualAddress(stack_pointer));

    let cpu_id = apic_id as CpuId;
    super::per_cpu_data::create_all(cpu_id);
    // TODO: populate cpu_state w/ the taskmap
    let cpu_state = CpuState::get(cpu_id);
    let cpu_stack = CpuStack::get(cpu_id);
    cpu_state.apic_id = u8::try_from(apic_id).unwrap();
    cpu_state.config = config.get_page_ptr();

    trampoline.set_stack_pointer(cpu_stack.base.0); // TODO: accept the `cpu_stack` itself?
    trampoline.set_cpu_state(cpu_state);

    let (_, apic_flags) = x86_64::registers::model_specific::ApicBase::read();
    let apic_enabled = apic_flags.contains(ApicBaseFlags::LAPIC_ENABLE);
    let x2apic_enabled = apic_flags.contains(ApicBaseFlags::X2APIC_ENABLE);

    if apic_enabled {
        println!("lapic is enabled");
    }
    if x2apic_enabled {
        println!("x2apid is enabled");
    }

    if x2apic_enabled {
        unsafe { startup_ap_x2apic(
            apic_id,
            local_apic_base,
            trampoline); }
    } else {
        unsafe { startup_ap_lapic(
            apic_id,
            local_apic_base,
            trampoline); }
    }
}

unsafe fn startup_ap_x2apic(
    apic_id: u32, 
    _local_apic_base: Address,
    trampoline: &Trampoline) {

    let mut x2apic_msr = x86_64::registers::model_specific::Msr::new(0x830);

    let mut icr_low_value = 0x00004500; // INIT IPI, level-triggered
    let x2apic_icr_value = (apic_id as u64) << 32 | icr_low_value as u64;
    unsafe {
        x2apic_msr.write(x2apic_icr_value);
    }

    // delay 10ms
    timer_delay(Duration::from_millis(10));
    // TODO: How to read status from x2apic?

    // Send Startup IPI (SIPI) to the APIC ID with the trampoline vector
    icr_low_value = 0x00004600 | (trampoline.get_vector() as u32); // SIPI with vector
    let x2apic_icr_value = (apic_id as u64) << 32 | icr_low_value as u64;
    unsafe {
        x2apic_msr.write(x2apic_icr_value);
    } 

    // delay 200us
    timer_delay(Duration::from_micros(200));
    // TODO: read status (skip second SIPI if not required)

    // Optional: Send second SIPI to the APIC ID with the trampoline vector
    let x2apic_icr_value = (apic_id as u64) << 32 | icr_low_value as u64;
    unsafe {
        x2apic_msr.write(x2apic_icr_value);
    }
}

unsafe fn startup_ap_lapic(
    apic_id: u32, 
    local_apic_base: Address,
    trampoline: &Trampoline) {

    let icr_high = local_apic_base + 0x310; // ICR High register offset
    let icr_low = local_apic_base + 0x300;  // ICR Low register offset

    // Sent init IPI to the APIC ID
    let icr_high_value = apic_id << 24;
    let mut icr_low_value = 0x00004500; // INIT IPI, level-triggered
    unsafe { write_volatile(icr_high as *mut u32, icr_high_value); }
    unsafe { write_volatile(icr_low as *mut u32, icr_low_value); }
    let result = unsafe { read_volatile(icr_low as *const u32) };
    println!("Wrote {:x} {:x} to ICR result {:x}", icr_high_value, icr_low_value, result);

    // delay 10ms
    timer_delay(Duration::from_millis(10));
    let result = unsafe { read_volatile(icr_low as *const u32) };
    println!("result {:x}", result);

    // Send Startup IPI (SIPI) to the APIC ID with the trampoline vector
    icr_low_value = 0x00004600 | (trampoline.get_vector() as u32); // SIPI with vector
    unsafe { write_volatile(icr_high as *mut u32, icr_high_value); }
    unsafe { write_volatile(icr_low as *mut u32, icr_low_value); }
    let result = unsafe { read_volatile(icr_low as *const u32) };
    println!("Wrote {:x} {:x} to ICR result {:x}", icr_high_value, icr_low_value, result);

    // delay 200us
    timer_delay(Duration::from_micros(200));
    let result = unsafe { read_volatile(icr_low as *const u32) };
    println!("result {:x}", result);

    // optional?

    // Send second SIPI to the APIC ID with the trampoline vector
    unsafe { write_volatile(icr_high as *mut u32, icr_high_value); }
    unsafe { write_volatile(icr_low as *mut u32, icr_low_value); }
    println!("Wrote {:x} {:x} to ICR", icr_high_value, icr_low_value);
}