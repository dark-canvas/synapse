use crate::arch::x86_64::pager::Pager;
use crate::arch::x86_64::tsc::TscReading;
use crate::page_based::SortedList;
use crate::traits::Queue;
use super::TaskHandle;

type BlockedTaskList = SortedList<&'static Pager, TscReading, TaskHandle>;

impl Queue for BlockedTaskList
{
    type Type = ( TscReading, TaskHandle );

    fn dequeue(&mut self) -> Option<Self::Type> {
        self.pop_front().ok()
    }

    fn enqueue(&mut self, data: Self::Type) {
        self.insert(data.0, data.1)
            .expect("failed to insert blocked task");
    }
}