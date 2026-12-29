use core::{ops::Add, time::Duration};
use crate::arch::x86_64::{pit::timer_delay, smp::CpuState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TscReading(u64);

impl TscReading {
    pub fn new(val: u64) -> Self {
        TscReading(val)
    }
    pub fn from_duration(duration: Duration) -> Self {
        let cpu_state = CpuState::get_local_cpu_state();
        TscReading(
            (duration.as_millis() as u64) * (cpu_state.tsc_ticks_per_ms as u64))
    }

    pub fn as_u64(&self) -> u64 {
        self.0
    }
}

impl Add for TscReading {
    type Output = TscReading;

    fn add(self, rhs: Self) -> Self::Output {
        TscReading(self.0 + rhs.0)
    }
}

macro_rules! rdtsc {
    () => {{
        let low: u32;
        let high: u32;

        unsafe {
            core::arch::asm!(
                "lfence",
                "rdtsc",
                out("eax") low,
                out("edx") high,
                options(nostack, preserves_flags)
            );
        }

        TscReading::new(((high as u64) << 32) | low as u64)
    }};
}

pub(crate) use rdtsc;

// init/calibrate
pub fn init() {
    let cpu_state = CpuState::get_local_cpu_state();
    let calibration_ms = 50;
    let calibration_duration = Duration::from_millis(calibration_ms);

    let initial_ticks = rdtsc!().as_u64();
    timer_delay(calibration_duration);
    let final_ticks = rdtsc!().as_u64();

    let ticks_per_ms = (final_ticks - initial_ticks) / calibration_ms;
    println!("tsc rate {} ticks/ms", ticks_per_ms);

    cpu_state.tsc_ticks_per_ms = ticks_per_ms.try_into().unwrap();
}

