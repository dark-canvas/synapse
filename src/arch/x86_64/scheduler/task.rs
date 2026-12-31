use core::arch::asm;

use x86_64::registers::segmentation::CS;
use x86_64::registers::segmentation::SS;
use x86_64::registers::segmentation::Segment;

use super::TaskMap;
use crate::CpuId;
use crate::arch::x86_64::gdt::RING_3_CODE_SELECTOR;
use crate::arch::x86_64::gdt::RING_3_DATA_SELECTOR;
use crate::arch::x86_64::global_data::GlobalData;
use crate::arch::x86_64::scheduler::TaskHandle;
use crate::arch::x86_64::util::register_snapshot::RegisterSnapshot;
use crate::arch::x86_64::X86_PAGER;
use crate::arch::x86_64::pager::X86AddressSpace;
use crate::page_based::Queue;
use crate::pager::Pager;
use crate::pager::VirtualAddress;
use crate::scheduler::Task as TaskInterface;
use crate::scheduler::TaskHandle as TaskHandleInterface;
use crate::scheduler::TaskList as TaskListInterface;
use crate::scheduler::TaskMap as _;
use crate::scheduler::TaskState;

extern "sysv64" fn kernel_task_trampoline(func: fn()) -> ! {
    func();
    loop {
        x86_64::instructions::hlt();
    }
}

// TODO: just round up to 32k?
#[allow(dead_code)]
#[repr(C)]
pub struct Task {
    pub registers: RegisterSnapshot,     // set in yield_task assembly, don't move
    pub rip: u64,                        // set in yeild task assembly, don't move
    pub rflags: u64,                     // set in yield task assembly, don't move
    pub cr3: u64, // physical address and flags
    pub user_gs_base: VirtualAddress,
    pub kernel_stack_pointer: VirtualAddress, // points into kernel_stack
    pub state: TaskState,
    pub cs: u16,
    pub ss: u16,
    pub cpu: CpuId,                      // The last CPU the task ran on
    pub id: TaskHandle,
    pub kernel_stack: [u8; 16*1024],     // each task needs its own kernel stack
    pub io_bitmap: Option<&'static [u8; 8193]>,
}

pub type TaskList<P> = Queue<P, TaskHandle>;

impl<P: Pager> TaskListInterface for TaskList<P> {
    type TaskHandle = TaskHandle;

    fn dequeue(&mut self) -> Option<Self::TaskHandle> {
        self.dequeue().ok()
    }

    fn enqueue(&mut self, handle: Self::TaskHandle) {
        self.enqueue(handle);
    }
}

#[allow(dead_code)]
impl Task {
    pub fn initialize_kernel_task(&mut self, func: fn()) {
        //self.registers.rdi = func as usize as u64;

        // just set rip to func?
        //self.rip = kernel_task_trampoline as *const () as u64;
        self.rip = func as *const () as u64;
        
        //let offset = self.kernel_stack.len() - 8; // Reserve space for the return address
        //self.kernel_stack[offset..].copy_from_slice(&self.rip.to_le_bytes());
        
        let stack_top = self.kernel_stack.as_ptr() as u64
            + self.kernel_stack.len() as u64;
        self.kernel_stack_pointer = VirtualAddress(stack_top);
        self.registers.rsp = stack_top; // - 8;

        self.rflags = 0x202; // Interrupt Enable flag
        self.cr3 = X86_PAGER.get().unwrap().get_kernel_cr3();
        // alloc addr space here
        self.cs = CS::get_reg().0;
        self.ss = SS::get_reg().0;
        self.state = TaskState::Ready;

        println!("Kernel Task initialized with RIP: {:#x}, RSP: {:#x}, RDI: {:#x}, RFLAGS: {:#x}, CR3: {:#x}", 
            self.rip, self.registers.rsp, self.registers.rdi, self.rflags, self.cr3);

        // id, stack and io bitmap are initialized when return from the task_map
    }

    pub fn initialize_user_task(
        &mut self,
        address_space: X86AddressSpace,
        entry: VirtualAddress,
        stack_pointer: VirtualAddress,
    ) {
        self.rip = entry.0;
        
        let stack_top = self.kernel_stack.as_ptr() as u64
            + self.kernel_stack.len() as u64;
        self.kernel_stack_pointer = VirtualAddress(stack_top);
        
        self.registers.rsp = stack_pointer.0;

        self.rflags = 0x202; // Interrupt Enable flag
        self.cr3 = address_space.cr3();
        self.cs = RING_3_CODE_SELECTOR;
        self.ss = RING_3_DATA_SELECTOR;
        self.state = TaskState::Ready;

        println!("User Task initialized with RIP: {:#x}, RSP: {:#x}, RDI: {:#x}, RFLAGS: {:#x}, CR3: {:#x}", 
            self.rip, self.registers.rsp, self.registers.rdi, self.rflags, self.cr3);

    }
}

impl TaskInterface for Task {
    type TaskHandle = TaskHandle;

    fn get_handle(&self) -> TaskHandle {
        self.id
    }
}
