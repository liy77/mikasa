//! Shared bounded service ABI used by the checked VM, JIT and hosted AOT runtime.
//! No raw pointers or OS descriptors are exposed to Mikasa.
#![forbid(unsafe_code)]

include!("../../../../std/host_process.rs");

mod ai;
mod browser;
mod buffer;
mod c_ffi;
mod compression;
mod cpu;
mod data;
#[path = "../../../../std/native_effect.rs"]
#[allow(dead_code)]
mod effect;
mod events;
mod formats;
mod gpu;
mod image;
mod io;
mod js;
mod math;
mod mqtt;
mod net;
mod path;
mod pdf;
mod process;
mod pubsub;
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

pub(crate) const BANK_SIZE: usize = 1 << 20;

#[derive(Default)]
pub(crate) struct ServiceState {
    paths: path::PathBufState,
    ai: ai::AiState,
    buffers: buffer::Buffers,
    schema: schema::SchemaState,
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
    js: js::JsState,
    mqtt: mqtt::MqttState,
    quic: quic::QuicState,
    system: system::SystemState,
    tls: tls::TlsState,
    uikit: uikit::UiState,
    ws: ws::WsState,
}

impl ServiceState {
    pub(crate) fn disable_cpu_affinity(&mut self) {
        self.cpu.disable_affinity();
    }
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        if bank.len() != BANK_SIZE {
            return Err("native services: invalid bank size".into());
        }
        match op {
            100..=199 => self.net.invoke(op, args, bank),
            200..=299 => self.io.invoke(op, args, bank),
            300..=399 => self.mqtt.invoke(op, args, bank),
            400..=499 => self.quic.invoke(op, args, bank),
            500..=599 => data::invoke(op, args, bank),
            600..=699 => self.tls.invoke(op, args, bank),
            736..=744 => Ok(path::invoke(op, args, bank)),
            1250..=1261 => Ok(path::pathbuf_invoke(&mut self.paths, op, args, bank)),
            700..=735 | 745..=749 => self.system.invoke(op, args, bank),
            1400..=1429 => self.system.invoke(op, args, bank),
            750..=759 => self.buffers.invoke(op, args, bank),
            760..=779 => {
                let result = self.ws.invoke(op, args, bank)?;
                self.events.ws_result(op, args, result, bank);
                Ok(result)
            }
            780..=799 => self.pubsub.invoke(op, args, bank),
            800..=805 => zip::invoke(op, args, bank),
            810..=821 => compression::invoke(op, args, bank),
            830..=839 | 1230..=1243 => uikit::invoke(&mut self.uikit, op, args, bank),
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
            940..=959 => self.cpu.invoke(op, args, bank),
            960..=989 => self.tasks.invoke(op, args, bank),
            1000..=1019 | 1210..=1225 => self.images.invoke(op, args, bank),
            1160..=1177 => self.pdfs.invoke(op, args, bank),
            1040..=1059 => self.c.invoke(op, args, bank),
            1060..=1070 => self.js.invoke(op, args, bank),
            1080..=1099 => process::process(&mut self.process, op, args, bank),
            1100..=1109 | 1240..=1246 => process::terminal(op, args, bank),
            1110..=1117 => self.ai.invoke(op, args, bank),
            1140..=1146 => self.schema.invoke(op, args, bank),
            1147 => Ok(effect::effect_now()),
            1148..=1152 => self.schema.invoke(op, args, bank),
            1180..=1187 => self.browsers.invoke(op, args, bank),
            1290..=1298 => Ok(self.shared_int.invoke(op, args, bank)),
            _ => Err("native services: unknown operation".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
