//! Shared bounded service ABI used by the checked VM, JIT and hosted AOT runtime.
//! No raw pointers or OS descriptors are exposed to Mikasa.
#![forbid(unsafe_code)]

include!("../../../../std/host_process.rs");

mod ai;
#[path = "../../../../std/asm_wat.rs"]
mod asm_wat;
mod browser;
mod buffer;
mod c_ffi;
mod compression;
mod container;
mod cpu;
#[cfg(feature = "crypto")]
mod data;
#[allow(dead_code)]
mod effect {
    include!("../../../../std/native_effect.rs");
    pub mod runtime {
        include!("../../../../std/native_effect_runtime.rs");
    }
}
#[cfg(feature = "db")]
mod db;
mod events;
mod formats;
#[cfg(feature = "gpu")]
mod gpu;
mod http_server;
#[cfg(feature = "image")]
mod image;
mod io;
mod js;
mod kv;
mod math;
mod mqtt;
mod net;
mod path;
#[cfg(feature = "pdf")]
mod pdf;
mod process;
mod pubsub;
#[cfg(feature = "quic")]
mod quic;
mod schema;
mod shared_int;
mod system;
mod system_advanced;
mod tasks;
mod tls;
mod uikit;
mod ws;
mod zip;

/// Error for a service that this build left out.
#[cfg(not(all(
    feature = "db",
    feature = "gpu",
    feature = "image",
    feature = "pdf",
    feature = "quic"
)))]
fn missing_feature(service: &str, feature: &str) -> String {
    format!("native services: {service} is not included in this build; rebuild with --features {feature}")
}

/// Stands in for a service whose Cargo feature is off. Every call fails.
#[cfg(not(all(
    feature = "db",
    feature = "gpu",
    feature = "image",
    feature = "pdf",
    feature = "quic"
)))]
macro_rules! missing_service {
    ($module:ident, $state:ident, $service:literal, $feature:literal) => {
        mod $module {
            #[derive(Default)]
            pub(super) struct $state;
            impl $state {
                pub(super) fn invoke(
                    &mut self,
                    _op: i64,
                    _args: [i64; 4],
                    _bank: &mut [u8],
                ) -> Result<i64, String> {
                    Err(super::missing_feature($service, $feature))
                }
            }
        }
    };
}
#[cfg(not(feature = "db"))]
missing_service!(db, DbState, "@db", "db");
#[cfg(not(feature = "gpu"))]
missing_service!(gpu, GpuState, "@gpu", "gpu");
#[cfg(not(feature = "image"))]
missing_service!(image, ImageState, "@image", "image");
#[cfg(not(feature = "pdf"))]
missing_service!(pdf, PdfState, "@pdf", "pdf");
#[cfg(not(feature = "quic"))]
missing_service!(quic, QuicState, "@quic", "quic");

pub(crate) const BANK_SIZE: usize = 1 << 25;
/// Low part of the bank addressed directly by the guest. Only bank-aware
/// calls need to transfer it when the host cannot map the guest bank. Managed buffers start here and travel only while allocated.
pub(crate) const BANK_FLOOR: usize = 1 << 20;
/// Half-open ranges shared by the pipe broker and the emitted guest stub.
/// These operations never read the guest bank. Only allocate/free can
/// change it, and those calls report the changed region via bank_touched.
pub(crate) const SCALAR_RANGES: &[(u32, u32)] = &[
    (230, 231), // stdin_pending
    (653, 657), // timeout, redirects, send, status
    (659, 660), // close
    (662, 664), // length, kind
    (666, 667), // options
    (672, 673), // preconnect
    (677, 682), // start, wait, send_checked, set/get protocol
    (750, 754), // buffer new/size/base/free
];

pub(crate) fn scalar_only(op: i64) -> bool {
    SCALAR_RANGES
        .iter()
        .any(|&(lo, hi)| (i64::from(lo)..i64::from(hi)).contains(&op))
}

#[derive(Default)]
pub(crate) struct ServiceState {
    paths: path::PathBufState,
    containers: container::Plans,
    ai: std::sync::Arc<ai::AiState>,
    buffers: buffer::Buffers,
    schema: schema::SchemaState,
    db: db::DbState,
    effects: effect::runtime::Sessions,
    shared_int: shared_int::SharedIntState,
    browsers: browser::BrowserState,
    c: c_ffi::CState,
    formats: formats::FormatsState,
    events: events::Events,
    cpu: cpu::CpuState,
    gpu: gpu::GpuState,
    images: image::ImageState,
    pdfs: pdf::PdfState,
    tasks: tasks::TaskState,
    net: net::NetState,
    process: process::ProcessRegistry,
    pubsub: pubsub::PubsubState,
    io: io::IoState,
    http_server: http_server::HttpServerState,
    js: js::JsState,
    mqtt: mqtt::MqttState,
    quic: quic::QuicState,
    system: system::SystemState,
    tls: tls::TlsState,
    uikit: uikit::UiState,
    ws: ws::WsState,
}

pub(crate) enum Detached {
    Http(Box<mikasa_http::HttpRequest>),
    Ai(std::sync::Arc<ai::AiState>, i64, i64, String),
    Stream(std::sync::Arc<ai::AiState>, i64, i64, i64),
    C(Box<dyn FnOnce() -> Result<i64, String> + Send>),
}

pub(crate) enum Finished {
    Http(Box<mikasa_http::HttpResponse>),
    Value(i64),
    Failed(String),
}

impl Detached {
    pub(crate) fn run(self) -> Finished {
        match self {
            Detached::Http(r) => Finished::Http(Box::new(r.send_hosted())),
            Detached::Ai(all, handle, mode, input) => {
                Finished::Value(all.request(handle, mode, &input))
            }
            Detached::Stream(all, handle, mode, ms) => Finished::Value(all.next(handle, mode, ms)),
            Detached::C(call) => match call() {
                Ok(v) => Finished::Value(v),
                Err(e) => Finished::Failed(e),
            },
        }
    }
}

impl ServiceState {
    /// How much of the bank is in use; the service pipe transfers only that.
    pub(crate) fn bank_touched(&self, op: i64) -> (usize, usize) {
        if op == 750 || op == 753 {
            self.buffers.touched()
        } else {
            (0, 0)
        }
    }

    /// Takes a blocking network call out of the shared state, so that it can wait elsewhere.
    pub(crate) fn detach(&mut self, op: i64, args: [i64; 4], bank: &[u8]) -> Option<Detached> {
        if cfg!(feature = "lean") {
            return None;
        }
        let bank = &bank[..self.bank_extent()];
        match op {
            1466..=1469 => self.c.take(op, args).map(Detached::C),
            655 => Some(Detached::Http(Box::new(self.tls.http_request(args[0])?))),
            1113 if !matches!(args[1], 2 | 7 | 8) => {
                let input = ai::input(bank, args[2], args[3])?;
                Some(Detached::Ai(self.ai.clone(), args[0], args[1], input))
            }
            1116 if matches!(args[1], 0 | 1 | 2 | 4) || (args[1] == 3 && args[2] > 0) => {
                Some(Detached::Stream(self.ai.clone(), args[0], args[1], args[2]))
            }
            _ => None,
        }
    }

    pub(crate) fn attach(&mut self, done: Finished) -> i64 {
        match done {
            Finished::Http(r) => self.tls.http_keep(*r),
            Finished::Value(v) => v,
            Finished::Failed(_) => -1,
        }
    }

    pub(crate) fn http_summary(&self, id: i64) -> Option<[i64; 3]> {
        self.tls.http_summary(id)
    }

    /// Start and length of a live managed buffer.
    pub(crate) fn buffer_region(&self, id: i64) -> Option<(usize, usize)> {
        self.buffers.region(id)
    }

    pub(crate) fn bank_extent(&self) -> usize {
        self.buffers.extent()
    }

    pub(crate) fn disable_cpu_affinity(&mut self) {
        self.cpu.disable_affinity();
    }
    /// The runtime tailored to programs that use only @std, @fs, @terminal,
    /// paths and the pure helpers: every other service is left out of the binary.
    #[cfg(feature = "lean")]
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        if bank.len() != BANK_SIZE {
            return Err("native services: invalid bank size".into());
        }
        if (750..=759).contains(&op) {
            return self.buffers.invoke(op, args, bank);
        }
        let bank = &mut bank[..self.bank_extent()];
        match op {
            200..=299 => self.io.invoke(op, args, bank),
            736..=744 => Ok(path::invoke(op, args, bank)),
            1250..=1261 => Ok(path::pathbuf_invoke(&mut self.paths, op, args, bank)),
            700..=735 | 745..=749 | 1400..=1431 | 1433..=1436 => self.system.invoke(op, args, bank),
            850..=879 => math::invoke(op, args, bank),
            960..=989 => self.tasks.invoke(op, args, bank),
            1080..=1099 => process::process(&mut self.process, op, args, bank),
            1100..=1109 | 1240..=1247 => process::terminal(op, args, bank),
            _ => Err(format!(
                "native services: operation {op} is not in this runtime"
            )),
        }
    }

    #[cfg(not(feature = "lean"))]
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        if bank.len() != BANK_SIZE {
            return Err("native services: invalid bank size".into());
        }
        // Managed allocation/release can zero the inactive suffix. All other
        // service calls must see exactly the live prefix transferred by the
        // hosted guest, including in VM and JIT. Unallocated upper offsets
        // must never read stale host data or silently lose writes in AOT.
        if (750..=759).contains(&op) {
            return self.buffers.invoke(op, args, bank);
        }
        let bank = &mut bank[..self.bank_extent()];
        #[cfg(not(feature = "quic"))]
        if (op == 680 && args[1] == 3) || (op == 1540 && args[3] == 3) {
            return Err(missing_feature("HTTP/3", "quic"));
        }
        match op {
            100..=199 => self.net.invoke(op, args, bank),
            200..=299 => self.io.invoke(op, args, bank),
            300..=399 => self.mqtt.invoke(op, args, bank),
            400..=499 => self.quic.invoke(op, args, bank),
            #[cfg(feature = "crypto")]
            500..=599 => data::invoke(op, args, bank),
            600..=699 => self.tls.invoke(op, args, bank),
            736..=744 => Ok(path::invoke(op, args, bank)),
            1250..=1261 => Ok(path::pathbuf_invoke(&mut self.paths, op, args, bank)),
            700..=735 | 745..=749 => self.system.invoke(op, args, bank),
            1400..=1431 | 1433..=1436 => self.system.invoke(op, args, bank),
            1555 => {
                let [offset, length, capacity, mode] = args;
                if !(1..=capacity).contains(&length) || capacity > (BANK_SIZE - BANK_FLOOR) as i64 {
                    return Ok(-1);
                }
                let Ok(start) = usize::try_from(offset) else {
                    return Ok(-1);
                };
                let Some(region) = bank.get_mut(start..start.saturating_add(capacity as usize))
                else {
                    return Ok(-1);
                };
                let Ok(text) = std::str::from_utf8(&region[..length as usize]) else {
                    return Ok(-2);
                };
                let result = match mode {
                    0 => asm_wat::assemble_wat(text),
                    1 => asm_wat::assemble_component(text),
                    2..=8 => {
                        let arch = ["x86", "x64", "arm32", "thumb", "arm64", "rv32", "rv64"]
                            [(mode - 2) as usize];
                        asm_wat::assemble_target(arch, text)
                    }
                    _ => return Ok(-2),
                };
                match result {
                    Err(code) => Ok(-code),
                    Ok(bytes) => {
                        let n = bytes.len();
                        if n > region.len() {
                            return Ok(n as i64);
                        }
                        for (dest, byte) in region.iter_mut().zip(bytes) {
                            *dest = byte as u8;
                        }
                        Ok(n as i64)
                    }
                }
            }
            1530..=1535 => Ok(kv::invoke(op, args, bank)),
            #[cfg(feature = "db")]
            1560..=1565 => Ok(db::invoke(&mut self.db, op, args, bank)),
            #[cfg(not(feature = "db"))]
            1560..=1565 => self.db.invoke(op, args, bank),
            1500..=1512 => Ok(self.containers.invoke(op, args, bank)),
            1540 if args[2] != 0 || args[3] != 0 => {
                let config = match self.tls.https_config(args[2]) {
                    Ok(config) => config,
                    Err(code) => return Ok(code),
                };
                Ok(self
                    .http_server
                    .bind_secure(args, bank, config)
                    .unwrap_or_else(|code| code))
            }
            1536..=1537 | 1540..=1549 => Ok(self.http_server.invoke(op, args, bank)),
            760..=779 => {
                let result = self.ws.invoke(op, args, bank)?;
                self.events.ws_result(op, args, result, bank);
                Ok(result)
            }
            780..=799 => self.pubsub.invoke(op, args, bank),
            800..=805 => zip::invoke(op, args, bank),
            810..=821 => compression::invoke(op, args, bank),
            830..=839 | 1230..=1239 | 1270..=1274 | 1470..=1476 | 1480..=1488 => {
                uikit::invoke(&mut self.uikit, op, args, bank)
            }
            850..=879 => math::invoke(op, args, bank),
            880..=899 => self.formats.invoke(op, args, bank),
            909 => {
                if self.ws.contains(args[0]) {
                    Ok(self.events.attach_ws(args[0]))
                } else {
                    Ok(-2)
                }
            }
            900..=919 => self.events.invoke(op, args, bank),
            920..=939 => self.gpu.invoke(op, args, bank),
            940..=959 | 1432 => self.cpu.invoke(op, args, bank),
            960..=989 => self.tasks.invoke(op, args, bank),
            1000..=1019 | 1210..=1226 | 1490..=1499 | 1550..=1553 => {
                self.images.invoke(op, args, bank)
            }
            1160..=1177 | 1554 => self.pdfs.invoke(op, args, bank),
            1040..=1059 | 1450..=1469 => self.c.invoke(op, args, bank),
            1060..=1070 => self.js.invoke(op, args, bank),
            1080..=1099 => process::process(&mut self.process, op, args, bank),
            1100..=1109 | 1240..=1247 => process::terminal(op, args, bank),
            1110..=1117 => ai::invoke(&self.ai, op, args, bank),
            1140..=1146 => self.schema.invoke(op, args, bank),
            1147 => Ok(effect::effect_now()),
            1148..=1152 => self.schema.invoke(op, args, bank),
            1153 => Ok(self.effects.dispatch(args[0], args[1], args[2], args[3])),
            1154 => Ok(self.effects.field(args[0], args[1])),
            1180..=1187 => self.browsers.invoke(op, args, bank),
            1290..=1299 => Ok(self.shared_int.invoke(op, args, bank)),
            _ => Err("native services: unknown operation".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_and_named_uikit_operations_have_distinct_opcodes() {
        let mut state = ServiceState::default();
        let mut bank = vec![0; BANK_SIZE];
        // Invalid terminal stream rejects before touching buffers or stdout.
        for op in 1240..=1243 {
            assert_eq!(state.invoke(op, [0; 4], &mut bank).unwrap(), -1);
        }
        // An invalid signal name rejects before touching the renderer.
        bank[..2].copy_from_slice(b"x\n");
        assert_eq!(state.invoke(1270, [0, 0, 2, 0], &mut bank).unwrap(), -3);
        assert_eq!(state.invoke(1271, [0, 0, 2, 1], &mut bank).unwrap(), -3);
        // String operations use a descriptor containing name and output/value ranges.
        for (slot, word) in bank[8..40]
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip([0i64, 2, 40, 1])
        {
            slot.copy_from_slice(&word.to_le_bytes());
        }
        assert_eq!(state.invoke(1272, [0, 8, 0, 0], &mut bank).unwrap(), -3);
        assert_eq!(state.invoke(1273, [0, 8, 0, 0], &mut bank).unwrap(), -3);
    }

    #[test]
    fn external_mui_windows_share_unique_bounded_handles_with_builder_windows() {
        let mut ui = uikit::UiState::default();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/mui/hello/hello.mui");
        let path = path.to_str().unwrap();
        let builder = ui.create("builder", 100, 100);
        assert!(builder > 0);
        let external = ui.open_mui(path);
        assert!(external > builder);
        assert_eq!(ui.status(builder), 0);
        assert_eq!(ui.status(external), 0);
        for _ in 0..14 {
            assert!(ui.open_mui(path) > external);
        }
        assert_eq!(ui.open_mui(path), -11);
        assert_eq!(ui.close(external), 0);
        assert!(ui.open_mui(path) > external);
        assert_eq!(ui.status(builder), 0);
    }

    #[test]
    fn optional_services_run_or_name_their_missing_feature() {
        let mut state = ServiceState::default();
        let mut bank = vec![0; BANK_SIZE];
        type Case = (bool, &'static str, &'static [(i64, [i64; 4])]);
        let cases: [Case; 5] = [
            (
                cfg!(feature = "db"),
                "db",
                &[(1560, [0; 4]), (1565, [0; 4])],
            ),
            (
                cfg!(feature = "gpu"),
                "gpu",
                &[(920, [0; 4]), (939, [0; 4])],
            ),
            (
                cfg!(feature = "image"),
                "image",
                &[
                    (1000, [0; 4]),
                    (1210, [0; 4]),
                    (1490, [0; 4]),
                    (1553, [0; 4]),
                ],
            ),
            (
                cfg!(feature = "pdf"),
                "pdf",
                &[(1160, [0; 4]), (1554, [0; 4])],
            ),
            (
                cfg!(feature = "quic"),
                "quic",
                &[(400, [0; 4]), (680, [0, 3, 0, 0]), (1540, [0, 0, 0, 3])],
            ),
        ];
        for (enabled, feature, ops) in cases {
            for &(op, args) in ops {
                let error = state.invoke(op, args, &mut bank).err().unwrap_or_default();
                assert_ne!(error, "native services: unknown operation", "{op}");
                assert_eq!(
                    error.contains(&format!("--features {feature}")),
                    !enabled,
                    "{op}: {error}"
                );
            }
        }
        // Services outside the optional set keep working in every build.
        assert!(state.invoke(750, [16, 0, 0, 0], &mut bank).unwrap() > 0);
        assert!(state.invoke(680, [0, 2, 0, 0], &mut bank).is_ok());
    }

    #[test]
    fn unknown_ops_and_bad_banks_do_not_dispatch() {
        let mut state = ServiceState::default();
        assert!(state.invoke(500, [0; 4], &mut []).is_err());
        let mut bank = vec![0; BANK_SIZE];
        assert!(state.invoke(-1, [0; 4], &mut bank).is_err());
        assert!(state.invoke(99, [0; 4], &mut bank).is_err());
        assert!(state.invoke(999, [0; 4], &mut bank).is_err());
        assert!(state.invoke(849, [0; 4], &mut bank).is_err());
    }
}
