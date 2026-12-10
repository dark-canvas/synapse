use super::Task;

#[repr(usize)]
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum ContextSwitchSource {
    TimerInterrupt = 0,
    SyscallYield = 1,
}

/// There's more than one way to cause a context switch in the scheduler.  Currently, the two ways are:
///   - The APIC timer interrupt, which is used to preemptively switch tasks after a time slice has expired
///   - The syscall yield, which is used to voluntarily switch tasks when a task is blocked
/// Possibly also other ways in the future:
///   - Kernel code yielding itself (forcing a context switch to another task)
/// 
/// The context switch code is written in assembly, and I'd rather not maintain multiple assembly implementations 
/// that, effectively, do the same thing (the only real difference is how the context switch was triggered).
/// 
/// This macro is designed to be used in the context of a naked function, and will generate the assembly code 
/// for the context switch.  The macro takes a single argument, which is the source of the context switch.
/// 
/// The main difference between each way the context switch is triggered is how the stack in constructed.
/// 
///                      | Timer Interrupt Stack |
/// Syscall Stack        | From Ring 3:          | From Ring 0:
/// -------------------- | --------------------- | --------------------
///  8(rsp): rflags      |  32(rsp): ring3 SS    |  16(rsp): rflags
///  0(rsp): ring3 RIP   |  24(rsp): ring3 RSP   |   8(rsp): ring0 CS
///                      |  16(rsp): rflags      |   0(rsp): ring0 RIP
///                      |   8(rsp): ring3 CS    |
///                      |   0(rsp): ring3 RIP   |
/// 
/// Note that the timer interrupt stack is constructed by the CPU when the interrupt occurs, and so is out 
/// of our control.  The syscall stack is constructed by our syscall handler, and so we can control how it 
/// is constructed.  While it doesn't contain the same details as the timer interrupt stacks, it pushes the 
/// values in the same order as they appear in the interrupt stack, which makes it easier to conditionally 
/// omit portions of the following assembly that don't apply for the syscall stack.
macro_rules! context_switch_handler {
    ($cs_source:expr) => {{
        // Enforce type safety at compile time
        const SOURCE: ContextSwitchSource = $cs_source;

        core::arch::naked_asm!(
        "    push %rdi",            // is now (%rsp), 8(%rsp) is rip
        
        // the syscall handler already handled swapgs for us
        ".if {timer_interrupt}",
        "    movq 16(%rsp), %rdi",  // therefore 16(%rsp) is CS
        // need to ensure we're using the kernel gs at this point
        // but the interrupt could have been called from either ring 0 or ring 3, so we need to swapgs to ensure we're using the kernel gs
        "    andq $0x3, %rdi",
        "    cmpq $0x0, %rdi",
        "    je 10f",           
        "    swapgs",               // bit 3 set, therefore coming from userland, must swap gs
        "10:", // TODO: update these labels (ordering)
        ".endif",

        // calculate the current task pointer by querying the current taskID from the cpu state, 
        // multiply by the size of a Task, and add the task map base address to it.
        "    xorq %rdi, %rdi",
        "    movl %gs:{current_task_offset}, %edi",
        "    subl $1, %edi",                   // subtract 1 to get the task index
        "    imulq ${task_size}, %rdi, %rdi",
        "    push %rax",
        "    movq ${task_map_base}, %rax",
        "    addq %rax, %rdi",                 // add the base of the task map
        "    pop %rax",

        // save all the x86-64 ABI clobbered/scratch registers first,
        // note rdi and rflags pushed on the stack
        "    movq %rax, {task_rax_offset}(%rdi)",
        "    movq %rbx, {task_rbx_offset}(%rdi)",
        "    movq %rcx, {task_rcx_offset}(%rdi)",
        "    movq %rdx, {task_rdx_offset}(%rdi)",
        "    movq %rsi, {task_rsi_offset}(%rdi)",
        "    movq %rbp, {task_rbp_offset}(%rdi)",
        "    movq %r8,   {task_r8_offset}(%rdi)",
        "    movq %r9,   {task_r9_offset}(%rdi)",
        "    movq %r10, {task_r10_offset}(%rdi)",
        "    movq %r11, {task_r11_offset}(%rdi)",
        "    movq %r12, {task_r12_offset}(%rdi)",
        "    movq %r13, {task_r13_offset}(%rdi)",
        "    movq %r14, {task_r14_offset}(%rdi)",
        "    movq %r15, {task_r15_offset}(%rdi)",

        // handle rdi
        "    pop %rax",
        "    movq %rax, {task_rdi_offset}(%rdi)",

        // TODO: syscall_yeild current pushes rip and rflags... if it also pushed cs, 
        // then this code would be the same!?
        // pop off the return stack and save it off
        "    pop %rax",  // rip
        "    movq %rax, {task_rip_offset}(%rdi)",
        ".if {timer_interrupt}",
        "    pop %rbx",  // cs               // if syscall pushes cs then it gets saved here automatically
        "    movw %bx, {task_cs_offset}(%rdi)",
        ".elseif {syscall_yield}",
        "    movw ${ring3_cs}, {task_cs_offset}(%rdi)",
        ".endif",
        "    pop %rax",  // rflags
        "    movq %rax, {task_rflags_offset}(%rdi)",

        ".if {timer_interrupt}",
        // if cs is not ring 0, then pop off the userland rsp and ss and save them off
        "    andq $0x3, %rbx",
        "    cmpq $0x0, %rbx",
        "    je 1f",
        "    pop %rax",  // rsp
        "    movq %rax, {task_rsp_offset}(%rdi)",
        "    pop %rax",  // ss
        "    movw %ax, {task_ss_offset}(%rdi)",
        // TODO: rather than jump to a call, we could push the label as the return address and jump to the function
        "    jmp 2f",  
        "1:",
        // if cs *is* ring 0, then rsp and ss needs to be saved off another way
        // we've already popped off the return stack, so rsp is where we'd want to save it
        "    movq %rsp, {task_rsp_offset}(%rdi)",
        "    movw ${ring0_ss}, {task_ss_offset}(%rdi)",
        ".elseif {syscall_yield}",
        "    movw ${ring3_ss}, {task_ss_offset}(%rdi)",
        "    movq %gs:{user_rsp_offset}, %rax",
        "    movq %rax, {task_rsp_offset}(%rdi)",
        ".endif",
        
        "2:",
        ".if {timer_interrupt}",
        "    callq timer_interrupt_handler_rust",
        ".elseif {syscall_yield}",
        //"    callq syscall_yield_handler_rust",
        "    callq scheduler_get_next_task",
        ".endif",

        // restore state from pending task (which rust code indicated)
        "    xorq %rdi, %rdi",
        "    movl %gs:{current_task_offset}, %edi",
        "    subl $1, %edi",                   // subtract 1 to get the task index
        "    imulq ${task_size}, %rdi, %rdi",  // immediate value is size_of::<Task>()
        "    movq ${task_map_base}, %rax",
        "    addq %rax, %rdi",                 // add the base of the task map

        "    jmp {scheduler_restore_task}",

            timer_interrupt = const matches!(SOURCE, ContextSwitchSource::TimerInterrupt) as u8,
            syscall_yield = const matches!(SOURCE, ContextSwitchSource::SyscallYield) as u8,
            current_task_offset = const core::mem::offset_of!(CpuState, current_tid),
            task_size = const core::mem::size_of::<Task>(),
            task_map_base = const TASK_MAP_BASE_ADDRESS.0,
            task_rax_offset = const core::mem::offset_of!(Task, registers.rax),
            task_rbx_offset = const core::mem::offset_of!(Task, registers.rbx),
            task_rcx_offset = const core::mem::offset_of!(Task, registers.rcx),
            task_rdx_offset = const core::mem::offset_of!(Task, registers.rdx),
            task_rsi_offset = const core::mem::offset_of!(Task, registers.rsi),
            task_rdi_offset = const core::mem::offset_of!(Task, registers.rdi),
            task_rbp_offset = const core::mem::offset_of!(Task, registers.rbp),
            task_rsp_offset = const core::mem::offset_of!(Task, registers.rsp),
            task_r8_offset  = const core::mem::offset_of!(Task, registers.r8),
            task_r9_offset  = const core::mem::offset_of!(Task, registers.r9),
            task_r10_offset = const core::mem::offset_of!(Task, registers.r10),
            task_r11_offset = const core::mem::offset_of!(Task, registers.r11),
            task_r12_offset = const core::mem::offset_of!(Task, registers.r12),
            task_r13_offset = const core::mem::offset_of!(Task, registers.r13),
            task_r14_offset = const core::mem::offset_of!(Task, registers.r14),
            task_r15_offset = const core::mem::offset_of!(Task, registers.r15),
            task_rip_offset = const core::mem::offset_of!(Task, rip),
            task_rflags_offset = const core::mem::offset_of!(Task, rflags),
            task_cs_offset = const core::mem::offset_of!(Task, cs),
            task_ss_offset = const core::mem::offset_of!(Task, ss),
            ring0_ss = const crate::arch::x86_64::gdt::RING_0_DATA_SELECTOR,
            ring3_cs = const crate::arch::x86_64::gdt::RING_3_CODE_SELECTOR,
            ring3_ss = const crate::arch::x86_64::gdt::RING_3_DATA_SELECTOR,
            user_rsp_offset = const core::mem::offset_of!(CpuState, current_user_stack_pointer),
            scheduler_restore_task = sym scheduler_restore_task,
            options(att_syntax)
        )
    }};
}

pub(crate) use context_switch_handler;

#[unsafe(naked)]
pub extern "sysv64" fn scheduler_restore_task() {
    core::arch::naked_asm!(
        ".global scheduler_restore_task",
        "scheduler_restore_task:",

        // depending on how we got here, we might be using the tss's rsp0, 
        // or we might be using the current task's rsp.
        // we can continue to use rsp0 to return to either ring0 or ring3, since we've configured
        // the size or rsp0 ourselves and know there's enough room to push the return stack and ss/rsp if needed.
        // If we're using a ring0 stack, then we know there's enough stack to return to another ring0 task, but 
        // there (technically...) may not be enough to return to a ring3 task... ??

        // if cs is not ring 0, we need to push ss and rsp first
        "    xorq %rcx, %rcx",          // TODO/REVISIT: why is this using bx and cx?  And why zero rcx?
        "    movw {task_cs_offset}(%rdi), %bx",
        "    movw %bx, %cx",
        "    andw $0x3, %bx",
        "    cmpw $0x0, %bx",
        "    jne 3f",
        // returning to ring 0, we we need to switch to that stack first
        "    movq {task_rsp_offset}(%rdi), %rsp",
        // TODO: REVISIT: should we also set ss here?
        "    jmp 4f",

        "3:",  // returning to ring 3, so push ss and rsp first
        "    xorq %rax, %rax",
        "    movw {task_ss_offset}(%rdi), %ax",
        "    push %rax",
        "    movq {task_rsp_offset}(%rdi), %rax",
        "    push %rax",
        "    swapgs", // also if returning to userland, swap to the user gs

        "4:", // common to both ring 0 and ring 3 return paths, push the rest of the return stack
        "    movq {task_rflags_offset}(%rdi), %rax",
        "    push %rax",
        "    push %rcx", // we already have the cs in rcx
        "    movq {task_rip_offset}(%rdi), %rax",
        "    push %rax",

        "    movq {task_rax_offset}(%rdi), %rax",
        "    movq {task_rbx_offset}(%rdi), %rbx",
        "    movq {task_rcx_offset}(%rdi), %rcx",
        "    movq {task_rdx_offset}(%rdi), %rdx",
        "    movq {task_rsi_offset}(%rdi), %rsi",
        "    movq {task_rbp_offset}(%rdi), %rbp",
        "    movq {task_r8_offset}(%rdi),  %r8",
        "    movq {task_r9_offset}(%rdi),  %r9",
        "    movq {task_r10_offset}(%rdi), %r10",
        "    movq {task_r11_offset}(%rdi), %r11",
        "    movq {task_r12_offset}(%rdi), %r12",
        "    movq {task_r13_offset}(%rdi), %r13",
        "    movq {task_r14_offset}(%rdi), %r14",
        "    movq {task_r15_offset}(%rdi), %r15",
        "    movq {task_rdi_offset}(%rdi), %rdi",

        "    iretq",
        task_rax_offset = const core::mem::offset_of!(Task, registers.rax),
        task_rbx_offset = const core::mem::offset_of!(Task, registers.rbx),
        task_rcx_offset = const core::mem::offset_of!(Task, registers.rcx),
        task_rdx_offset = const core::mem::offset_of!(Task, registers.rdx),
        task_rsi_offset = const core::mem::offset_of!(Task, registers.rsi),
        task_rdi_offset = const core::mem::offset_of!(Task, registers.rdi),
        task_rbp_offset = const core::mem::offset_of!(Task, registers.rbp),
        task_rsp_offset = const core::mem::offset_of!(Task, registers.rsp),
        task_r8_offset  = const core::mem::offset_of!(Task, registers.r8),
        task_r9_offset  = const core::mem::offset_of!(Task, registers.r9),
        task_r10_offset = const core::mem::offset_of!(Task, registers.r10),
        task_r11_offset = const core::mem::offset_of!(Task, registers.r11),
        task_r12_offset = const core::mem::offset_of!(Task, registers.r12),
        task_r13_offset = const core::mem::offset_of!(Task, registers.r13),
        task_r14_offset = const core::mem::offset_of!(Task, registers.r14),
        task_r15_offset = const core::mem::offset_of!(Task, registers.r15),
        task_rip_offset = const core::mem::offset_of!(Task, rip),
        task_rflags_offset = const core::mem::offset_of!(Task, rflags),
        task_cs_offset = const core::mem::offset_of!(Task, cs),
        task_ss_offset = const core::mem::offset_of!(Task, ss),
        options(att_syntax)
    );
}