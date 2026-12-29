use core::ffi::CStr;
use core::time::Duration;

use crate::arch::x86_64::global_data;
use crate::arch::x86_64::scheduler::ContextSwitchSource;
use crate::arch::x86_64::scheduler::context_switch_handler;
use crate::arch::x86_64::scheduler::scheduler_get_next_task;
use crate::arch::x86_64::smp::CpuState;
use crate::arch::x86_64::smp::get_current_task;
use crate::scheduler::Scheduler as _;
use crate::scheduler::TaskMap as _;

// REVISIT: as some point, each of these handlers should move to their own namespace, eg:
//          syscall::handlers::[syscall_]sleep_ns(), and probably they perform minimal 
//          operation and defer to the most likely module (in this examples case, the 
//          scheduler) to perform the bulk of the operation.

// TODO: my own err codes...
extern "sysv64" fn syscall_invalid() -> isize { -38 }

extern "sysv64" fn syscall_exit(return_code: u64) {
    println!("Exit w/ return code {}", return_code);
}

// TODO: need a generic way for syscalls to save off their params, call the 
// context_handler macro, and then the relevant rust code... ideally without needing 
// these interstitial functions like yield_task_asm

#[unsafe(naked)]
extern "sysv64" fn syscall_yield() {
    context_switch_handler!(
        ContextSwitchSource::Syscall,
        scheduler_get_next_task
    );
}

extern "sysv64" fn syscall_handle_sleep_ns() {
    let current_task_handle = get_current_task();
    // TODO: a lock-less read-only way to convert a task-handle to a task...
    // The API below takes a task-handle (should it take a task?) which 
    // means it'll have to lookup the task again...
    // We need to look it up here in order to get the saved parameters (namely 
    // the nanosecond wait time, in the rdi register))
    let global_data = global_data::GlobalData::get();
    let task_map = global_data.task_map.lock().unwrap();
    let task = task_map.get(current_task_handle).unwrap();
    drop(task_map);

    // as part of the context switch handler, all the registers have been saved, 
    // which includes the parameters (as passed in the syscalL) for this 
    // sleep_ns call
    let sleep_ns_duration = Duration::from_nanos(task.registers.rdi);
    let cpu_state = CpuState::get_local_cpu_state();
    cpu_state.scheduler.sleep_task(current_task_handle, sleep_ns_duration);

    scheduler_get_next_task();
}

#[unsafe(naked)]
extern "sysv64" fn syscall_sleep_ns(num_ns: u64) {
    // similar to yeild, we want to consume the return address, as this task is going to be 
    // put to sleep and therefore we wont be returning to this task.
    context_switch_handler!(
        ContextSwitchSource::Syscall,
        syscall_handle_sleep_ns
    );
}

extern "sysv64" fn syscall_read() {

}

extern "sysv64" fn syscall_write() {
    
}

extern "sysv64" fn syscall_resolve(path: &CStr) {
    
}

#[unsafe(naked)]
pub extern "C" fn syscall_handler()
{
    // Upon entry:
    //   rax = syscall number
    //   rcx = saved userland RIP
    //   r11 = saved userland RFLAGS
    //   rsp = still pointing at userland stack/RSP
    //
    // Arguments:
    //   rdi, rsi, rdx, r10, r8, r9 = syscall arguments
    //   rdi, rsi, rdx, rcx, r8, r9 = sysv64 expected arguments
    //                  ^^^
    //                  Adjustment required
    //
    // The arguments to syscall are arbitrary/kernel-dependent, but have been intentionally 
    // chosen to match sysv64 as much as possible.  However, syscall itself uses rcx, 
    // so the 4th argument uses r10 instead.
    // In order to convert the syscall arguments into what a sysv64 function 
    // expects, r10 must be assigned to rcx after rcx (containing the userland RIP)
    // has been saved.
    core::arch::naked_asm!(
        "swapgs",
        "movq %rsp, %gs:{user_rsp_offset}",
        "movq %gs:{kernel_rsp_offset}, %rsp",
        "push %r11",
        "push %rcx",
        "movq $(5f - 4f) / 4, %rcx",
        "cmpq %rcx, %rax",
        "jae 2f",

        "leaq 4f(%rip), %r11",          // base address of the jump table
        "movslq (%r11, %rax, 4), %rax", // Sign-extend 32-bit offset at (%r11 + %rax * 4) into %rax
        "addq %rax, %r11",              // add offset to the base address
        "movq %r10, %rcx",              // sysv64 expects argv4 in rcx (linux syscall puts it in r10... should I do the same?)
        "callq *%r11",
        "jmp 3f",

        "2:",
        "callq {invalid}",

        "3:",
        "popq %rcx",
        "popq %r11",
        "movq %gs:{user_rsp_offset}, %rsp",
        "swapgs",
        "sysretq",

        // table of 32-bit offsets from the base (4:) label
        ".align 4",
        "4:",
        ".long {exit} - 4b",
        ".long {yield} - 4b",
        ".long {sleep_ns} - 4b",
        ".long {read} - 4b",
        ".long {write} - 4b",
        ".long {resolve} - 4b",
        "5:",

        exit = sym syscall_exit,
        yield = sym syscall_yield,
        sleep_ns = sym syscall_sleep_ns,
        read = sym syscall_read,
        write = sym syscall_write,
        resolve = sym syscall_resolve,
        invalid = sym syscall_invalid,
        kernel_rsp_offset = const (core::mem::offset_of!(CpuState, current_kernel_stack_pointer)),
        user_rsp_offset = const (core::mem::offset_of!(CpuState, current_user_stack_pointer)),
        options(att_syntax)
    );
}


