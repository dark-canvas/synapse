#[cfg(target_arch = "x86_64")]
mod x86_64;

use satus_struct::config::Config;

use crate::errors::ErrCode;
use crate::types::CpuId;

pub fn init(config: &Config) {
    println!("Initializing architecture-specific components...");

    #[cfg(target_arch = "x86_64")]
    x86_64::init(config);
}

pub fn get_cpu_id() -> Result<CpuId, ErrCode> {
    #[cfg(target_arch = "x86_64")]
    self::x86_64::get_cpu_id()
}