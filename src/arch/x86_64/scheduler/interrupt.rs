use core::time::Duration;
use x86_64::structures::idt::InterruptStackFrame;
use super::context_switch::{
    context_switch_handler, ContextSwitchSource,
};
use crate::arch::x86_64::scheduler::{TASK_MAP_BASE_ADDRESS, Task};
use crate::arch::x86_64::x2apic;
use crate::arch::x86_64::smp::CpuState;
use crate::scheduler::Scheduler;

#[unsafe(naked)]
pub extern "x86-interrupt" fn timer_interrupt_handler(stack_frame: InterruptStackFrame)
{
    /* The stack constructed upon this call from ring 3::
     * rsp + 32: return stack selector (padded to 8 bytes),  } only if interrupt is 
     * rsp + 24: return rsp                                  } spawned from user space
     * rsp + 16: return rflags
     * rsp +  8: return code segment
     * rsp +  0: return instruction pointer
     * 
     * If the timer interrupt is called from ring 0, RSP and SS are not included.
     * Inspecting the RPL of CS can determine whether RSP and SS are there.
     */
    context_switch_handler!(
        ContextSwitchSource::TimerInterrupt,
        timer_interrupt_handler_rust
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn timer_interrupt_handler_rust() {

    let cpu_state = CpuState::get_local_cpu_state();
    let scheduler = &mut cpu_state.scheduler;

    // call common scheduler code
    scheduler.context_switch();

    // TODO/REVSIT: it would be nice if this was the last thing done in the assembly, 
    // and this function wasn't timer interrupt specific (but is just a container for the common 
    // rust context switch code).
    // The EOI is different based on whether the system has an LAPIC or X2APIC, though, so the 
    // assembly would have to handle that, and restore registers.
    // The timer delta could be calculated but not set yet, and as one of the last things, but 
    // that also depends on whether the LAPIC or X2APIC is being used (different MSGs)

    // For the LAPIC, you signal EOI by writing 0 to the EOI register, which is accessed differently 
    // depending on the APIC operating mode:
    // • xAPIC Mode (Memory-Mapped I/O): Write a 32-bit 0 to memory address 0xFEE000B0 
    //   (offset 0x0B0 from the LAPIC base address) using a standard movl instruction
    // • x2APIC Mode (MSR-Based): Write 0 to Model-Specific Register 0x80B (IA32_X2APIC_EOI) using 
    //   the wrmsr instruction (eax = 0, edx = 0, ecx = 0x80B).

    unsafe {
        cpu_state.lapic.end_of_interrupt();
    }

    // To start the x86-64 Local APIC (LAPIC) timer countdown, write a non-zero 32-bit value to the 
    // Initial Count Register (MMIO offset 0x380 or x2APIC MSR 0x838) after configuring the timer's 
    // divisor and LVT register.

    // re-enable the timer...
    x2apic::timer::timer_set(Duration::from_millis(10));
}
