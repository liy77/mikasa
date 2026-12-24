//! Host system information using sysinfo's portable OS implementations.
//! Only the current process is inspected; no account/process enumeration.
use serde_json::{json, Value};
use std::time::Instant;
use sysinfo::{
    Disks, Networks, ProcessRefreshKind, ProcessesToUpdate, System, MINIMUM_CPU_UPDATE_INTERVAL,
};

const INVALID: i64 = -1;
const MISSING: i64 = -11;
const UNREADY: i64 = -12;
const LIMIT: i64 = -9;

pub(super) struct HostInfo {
    sys: System,
    last_cpu: Instant,
    cpu_ready: bool,
}
impl Default for HostInfo {
    fn default() -> Self {
        let mut sys = System::new();
        sys.refresh_memory();
        sys.refresh_cpu_all();
        Self {
            sys,
            last_cpu: Instant::now(),
            cpu_ready: false,
        }
    }
}
fn integer(value: u64) -> Result<i64, i64> {
    i64::try_from(value).map_err(|_| LIMIT)
}
fn bounded_json(bank: &mut [u8], a: i64, b: i64, value: Value) -> Result<i64, i64> {
    let text = serde_json::to_vec(&value).map_err(|_| LIMIT)?;
    super::system::output(bank, a, b, &text)
}

impl HostInfo {
    fn refresh(&mut self) {
        self.sys.refresh_memory();
        if self.last_cpu.elapsed() >= MINIMUM_CPU_UPDATE_INTERVAL {
            self.sys.refresh_cpu_all();
            self.last_cpu = Instant::now();
            self.cpu_ready = true;
        }
    }
    fn usage(&self) -> Option<i64> {
        self.cpu_ready
            .then(|| self.sys.global_cpu_usage())
            .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
            .map(|v| (v * 100.0).round() as i64)
    }
    pub(super) fn invoke(
        &mut self,
        op: i64,
        [a, b, c, d]: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, i64> {
        if !sysinfo::IS_SUPPORTED_SYSTEM {
            return Err(MISSING);
        }
        let text_op = matches!(op,713..=717|730..=733);
        if (text_op && [c, d] != [0, 0]) || (!text_op && [a, b, c, d] != [0; 4]) {
            return Err(INVALID);
        }
        if matches!(op,717..=728|729..=730|733) {
            self.refresh();
        }
        match op {
            713..=717 => {
                let value = match op {
                    713 => System::name(),
                    714 => System::os_version(),
                    715 => System::kernel_version(),
                    716 => System::host_name(),
                    _ => self.sys.cpus().first().map(|cpu| cpu.brand().to_owned()),
                }
                .filter(|value| !value.is_empty())
                .ok_or(MISSING)?;
                super::system::output(bank, a, b, value.as_bytes())
            }
            718 => integer(self.sys.total_memory()),
            719 => integer(self.sys.available_memory()),
            720 => integer(self.sys.used_memory()),
            721 => integer(self.sys.free_memory()),
            722 => integer(self.sys.total_swap()),
            723 => integer(self.sys.used_swap()),
            724 => integer(System::uptime()),
            725 => integer(System::boot_time()),
            726 => integer(System::physical_core_count().ok_or(MISSING)? as u64),
            727 => integer(self.sys.cpus().len() as u64),
            728 => self.usage().ok_or(UNREADY),
            729 => Ok(0),
            730 => bounded_json(
                bank,
                a,
                b,
                json!({
                    "platform":std::env::consts::OS,"family":std::env::consts::FAMILY,
                    "architecture":std::env::consts::ARCH,"pointer_bits":usize::BITS,
                    "endianness":if cfg!(target_endian="little") {"little"} else {"big"},
                    "name":System::name(),"version":System::os_version(),"kernel":System::kernel_version(),
                    "hostname":System::host_name(),"uptime_seconds":System::uptime(),"boot_unix_seconds":System::boot_time(),
                    "logical_cores":self.sys.cpus().len(),"physical_cores":System::physical_core_count(),
                    "available_parallelism":std::thread::available_parallelism().ok().map(|n|n.get()),
                    "cpu_usage_basis_points":self.usage(),"memory_total_bytes":self.sys.total_memory(),
                    "memory_available_bytes":self.sys.available_memory(),"memory_used_bytes":self.sys.used_memory(),
                    "memory_free_bytes":self.sys.free_memory(),"swap_total_bytes":self.sys.total_swap(),
                    "swap_used_bytes":self.sys.used_swap(),"pid":std::process::id()
                }),
            ),
            731 => {
                let disks = Disks::new_with_refreshed_list();
                let mut list:Vec<_>=disks.list().iter().map(|disk|json!({
                    "name":disk.name().to_string_lossy(),"mount":disk.mount_point().to_string_lossy(),
                    "filesystem":disk.file_system().to_string_lossy(),"total_bytes":disk.total_space(),
                    "available_bytes":disk.available_space(),"removable":disk.is_removable()
                })).collect();
                list.sort_by(|x, y| x["mount"].as_str().cmp(&y["mount"].as_str()));
                bounded_json(bank, a, b, Value::Array(list))
            }
            732 => {
                let networks = Networks::new_with_refreshed_list();
                let mut list:Vec<_>=networks.list().iter().map(|(name,data)|json!({
                    "name":name,"received_bytes_total":data.total_received(),"transmitted_bytes_total":data.total_transmitted()
                })).collect();
                list.sort_by(|x, y| x["name"].as_str().cmp(&y["name"].as_str()));
                bounded_json(bank, a, b, Value::Array(list))
            }
            733 => {
                let list=self.sys.cpus().iter().map(|cpu|json!({
                    "name":cpu.name(),"brand":cpu.brand(),"frequency_mhz":cpu.frequency(),
                    "usage_basis_points":if self.cpu_ready && cpu.cpu_usage().is_finite() { Some((cpu.cpu_usage()*100.0).round() as i64) } else {None}
                })).collect();
                bounded_json(bank, a, b, Value::Array(list))
            }
            734 | 735 => {
                let pid = sysinfo::get_current_pid().map_err(|_| MISSING)?;
                self.sys.refresh_processes_specifics(
                    ProcessesToUpdate::Some(&[pid]),
                    true,
                    ProcessRefreshKind::nothing().with_memory(),
                );
                let process = self.sys.process(pid).ok_or(MISSING)?;
                integer(if op == 734 {
                    process.memory()
                } else {
                    process.virtual_memory()
                })
            }
            _ => Err(INVALID),
        }
    }
}
