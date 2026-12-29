//! Rust projects compile the same public .mika facades as Native and Astra.
//! Only import the host implementations needed by the selected modules.
use std::sync::LazyLock;
type Sources = (&'static str, &'static str);

macro_rules! facade {
    ($name:literal) => {
        concat!(
            include_str!(concat!("../../../../std/native_", $name, ".mika")),
            "\n",
            include_str!(concat!("../../../../std/native_easy_", $name, ".mika"))
        )
    };
}
macro_rules! host {
    ($name:literal) => {
        concat!(
            "\nmod ",
            $name,
            " {\n",
            include_str!(concat!(
                "../../../astra-vm/src/native_services/",
                $name,
                ".rs"
            )),
            "\n}\n"
        )
    };
}
macro_rules! binding {
    ($impl:expr, $state:literal, $body:literal) => {
        concat!(
            $impl,
            "\nuse mikasa_native_buffer::{Buffer,__mika_buffer_base,__mika_buffer_size,__mika_buffer_words,native_byte_get,native_byte_set,native_buffer_fill,native_move,__mika_count};\n",
            "thread_local! { static STATE: std::cell::RefCell<", $state, "> = std::cell::RefCell::default(); }\n",
            "fn native_service(op:i64,a:i64,b:i64,c:i64,d:i64)->i64 {
                if (750..=759).contains(&op) { return mikasa_native_buffer::native_service(op,a,b,c,d); }
                let args=[a,b,c,d];
                STATE.with_borrow_mut(|state| mikasa_native_buffer::with_bank(|bank| {",
            $body, "\n}))\n}\n"
        )
    };
}
macro_rules! service {
    ($name:literal, $state:literal) => {
        Some((
            facade!($name),
            binding!(host!($name), $state, "state.invoke(op,args,bank).unwrap()"),
        ))
    };
}
macro_rules! codec {
    () => {
        concat!(
            "\nmod zlib_bytes {\n",
            include_str!("../../../../std/zlib_bytes.rs"),
            "\n}\n"
        )
    };
}

const STREAM:&str=concat!(
    "use mikasa_native_buffer::{native_move,native_buffer_fill,native_byte_get,native_byte_set,with_bank};\nmod stream {\n",
    include_str!("../../../../std/stream_host.rs"),
    r#"
}
fn csv_invalid_limit()->!{panic!("csv_rewrite expects a record limit in 4..=786432")}
pub fn native_read(at:i64,len:i64)->i64{with_bank(|bank|stream::read(bank,at,len).unwrap())}
pub fn native_write(at:i64,len:i64){with_bank(|bank|stream::write(bank,at,len).unwrap())}
fn native_base64_pairs(src:i64,dst:i64,n:i64,table:i64){with_bank(|bank|stream::pairs(bank,src,dst,n,table,false).unwrap());}
fn native_base64_unpairs(src:i64,dst:i64,n:i64,table:i64)->i64{with_bank(|bank|stream::pairs(bank,src,dst,n,table,true).unwrap())}
"#
);

pub(super) fn sources(name: &str) -> Option<Sources> {
    match name {
        "native_base64"=>Some((include_str!("../../../../std/native/base64.mika"),STREAM)),
        "csv"=>Some((include_str!("../../../../std/native/csv.mika"),STREAM)),
        "zlib"=>Some((include_str!("../../../../std/native/zlib.mika"),STREAM)),
        "native_math" => Some((
            concat!(include_str!("../../../../std/math_geometry.mika"),"\n",facade!("math")),
            binding!(concat!(host!("math"),
                "fn native_math_to_bits64(value: f64) -> i64 { value.to_bits() as i64 }\n",
                "fn native_math_from_bits64(bits: i64) -> f64 { f64::from_bits(bits as u64) }\n",
                "fn native_math_to_bits32(value: f32) -> i64 { i64::from(value.to_bits()) }\n",
                "fn native_math_from_bits32(bits: i64) -> f32 { f32::from_bits(bits as u32) }\n"
            ),"()","math::invoke(op,args,bank).unwrap()")
        )),
        "native_net" => service!("net","net::NetState"),
        "native_gpu" => Some((facade!("gpu"),concat!(
            binding!(host!("gpu"),"gpu::GpuState","state.invoke(op,args,bank).unwrap()"),
            // Driver teardown must happen before Windows starts destroying
            // thread-local storage under the loader lock.
            "\npub struct Session;\nimpl Drop for Session {\n",
            "fn drop(&mut self) { STATE.with_borrow_mut(|s| *s = Default::default()); }\n}\n"
        ))),
        "native_mqtt" => service!("mqtt","mqtt::MqttState"),
        "native_quic" => service!("quic","quic::QuicState"),
        "native_formats" => service!("formats","formats::FormatsState"),
        "native_shared_int" => Some((include_str!("../../../../std/native_shared_int.mika"),
            binding!(host!("shared_int"),"shared_int::SharedIntState","state.invoke(op,args,bank)"))),
        "native_io" => Some((facade!("io"),binding!(concat!(
            "mod stdin_peek {\n",include_str!("../../../astra-vm/src/stdin_peek.rs"),"\n}\n",
            "mod stdlib { pub(crate) mod fs_portable {\n",include_str!("../../../../std/fs_portable.rs"),"\n}}\n",
            host!("io")),"io::IoState","state.invoke(op,args,bank).unwrap()"))),
        "native_cpu" => Some((facade!("cpu"),binding!(concat!(
            "mod cpu_platform {\n",include_str!("../../../astra-vm/src/cpu_platform.rs"),"\n}\n",host!("cpu")),
            "cpu::CpuState","if op==705 && args==[50,0,0,0] { std::thread::sleep(std::time::Duration::from_millis(50)); 0 } else { state.invoke(op,args,bank).unwrap() }"))),
        "awk" => Some((include_str!("../../../../std/awk_field.mika"),r#"
use mikasa_native_buffer::Buffer;
pub fn awk(input:&str, field:i64, separator:&str)->Vec<String> {
    input.lines().map(|record| awk_field(record,field,separator)).collect()
}
"#)),
        "crypto" => Some((include_str!("../../../../std/crypto.mika"),sources("native_data")?.1)),
        "native_data" => Some((facade!("data"),binding!(concat!(codec!(),host!("data")),"()","data::invoke(op,args,bank).unwrap()"))),
        "native_zip" => Some((facade!("zip"),binding!(concat!(codec!(),host!("compression"),host!("zip")),"()","zip::invoke(op,args,bank).unwrap()"))),
        "native_zlib_fast" => Some((facade!("zlib_fast"),binding!(concat!(codec!(),host!("compression")),"()","compression::invoke(op,args,bank).unwrap()"))),
        "native_tls" => Some((facade!("tls"),&TRANSPORT)),
        "native_http" => Some((facade!("http"),"use mikasa_native_tls::{TlsConfig,native_service};\nuse mikasa_native_buffer::{Buffer,__mika_buffer_base,__mika_buffer_size,__mika_buffer_words};")),
        "native_ws" => Some((facade!("ws"),binding!(concat!(host!("ws"),
            "use mikasa_native_events::{Event,EventEmitter,EventSubscription};\n"),"ws::WsState",
            "if op==909 {
                if state.contains(a) { mikasa_native_events::__attach_ws(a) } else { -2 }
            } else {
                let result=state.invoke(op,args,bank).unwrap();
                mikasa_native_events::__ws_result(op,args,result,bank);
                result
            }"))),
        _ => None,
    }
}

// The server must see the same TLS handles as a client in this program.
// Both @tls and @http reach this single state through mikasa_native_tls.
static TRANSPORT: LazyLock<String> = LazyLock::new(|| {
    let code = binding!(
        concat!(host!("tls"), host!("http_server")),
        "(tls::TlsState,http_server::HttpServerState)",
        "match op {
            1540 if c!=0 || d!=0 => match state.0.https_config(c) {
                Ok(config) => state.1.bind_secure(args,bank,config).unwrap_or_else(|code| code),
                Err(code) => code,
            },
            1536..=1537 | 1540..=1549 => state.1.invoke(op,args,bank),
            _ => state.0.invoke(op,args,bank).unwrap()
        }"
    );
    let host = code
        .replace(
            "#[path = \"http_client.rs\"]\nmod http_client;",
            host!("http_client"),
        )
        .replace("mikasa_http::", "crate::mikasa_http::")
        .replace("fn native_service(op:", "pub fn native_service(op:");
    format!("mod mikasa_http {{\n{}\n}}\n{host}", super::http_source())
});

pub(super) fn deps(name: &str) -> &'static [&'static str] {
    match name {
        "native_cpu" => &["sysinfo@!=0.37.2+system+apple-app-store","serde_json@1","libc@0.2","windows-sys@0.61.2+Win32_Foundation+Win32_System_Threading+Win32_System_SystemInformation"],
        "native_gpu" => &["wgpu@!=0.19.4+wgsl+dx12+metal","pollster@=0.3.0"],
        "native_formats" => &["quick-xml@0.40.1","toml@!1.1.2+std+serde+parse+display","serde_json@1"],
        "native_io" => &["libc@0.2"],
        "native_data" | "crypto" => &["sha2@0.10","hmac@0.12","aws-lc-rs@!=1.17.0+non-fips+prebuilt-nasm+unstable","argon2@=0.5.3","zeroize@=1.9.0","curve25519-dalek@!4+digest+zeroize","miniz_oxide@=0.8.9","zlib-rs@=0.6.10"],
        "native_zip" | "native_zlib_fast" => &["miniz_oxide@=0.8.9","zlib-rs@=0.6.10","libdeflater@=1.27.1"],
        "native_mqtt" => &["rumqttc@!=0.25.1+use-rustls-no-provider","rustls@!0.23+ring+std+tls12","webpki-roots@1"],
        "native_ws" => &["tungstenite@!=0.30.0+handshake","rustls@!0.23+ring+std+tls12","webpki-roots@1","url@2"],
        "native_quic" => &["quinn@!=0.11.11+runtime-tokio+rustls-ring","tokio@1.52.3+rt+rt-multi-thread+net+time+macros","bytes@1","rustls@!0.23+ring+std+tls12","webpki-roots@1"],
        _ => &[],
    }
}
