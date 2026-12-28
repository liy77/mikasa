//! Real, bounded GPU compute via wgpu's native DX12, Vulkan and Metal backends.
//! The guest supplies checked byte-bank offsets and service-local handles only.
#![forbid(unsafe_code)]
use std::{
    collections::HashMap,
    num::NonZeroU64,
    ops::Range,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
use wgpu::util::DeviceExt;

const INVALID: i64 = -1;
const NOT_FOUND: i64 = -2;
const UNSUPPORTED: i64 = -3;
const DEVICE_ERROR: i64 = -5;
const TOO_SMALL: i64 = -6;
const STALE: i64 = -7;
const LIMIT: i64 = -8;
const TIMEOUT: i64 = -9;
const MAX_ADAPTERS: usize = 64;
const MAX_DEVICES: usize = 8;
const MAX_BUFFERS: usize = 128;
const MAX_BUFFER: u64 = 16 << 20;
const MAX_BYTES: u64 = 64 << 20;
const MAX_PRODUCTS: u64 = 16_777_216;
const WAIT_MS: u64 = 10_000;
const MAX_PENDING: u64 = 32;
const BATCH: u64 = MAX_PENDING / 2;

struct AdapterSet {
    _instance: wgpu::Instance,
    adapters: Vec<wgpu::Adapter>,
}
struct Context {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter: i64,
    failed: Arc<AtomicBool>,
    submitted: AtomicU64,
    completed: Arc<AtomicU64>,
    pipelines: HashMap<i64, wgpu::ComputePipeline>,
}
struct Storage {
    device: i64,
    buffer: wgpu::Buffer,
    size: u64,
}

#[derive(Default)]
pub(super) struct GpuState {
    adapters: Option<AdapterSet>,
    devices: HashMap<i64, Context>,
    buffers: HashMap<i64, Storage>,
    next: i64,
    bytes: u64,
}

impl Drop for GpuState {
    fn drop(&mut self) {
        self.buffers.clear();
        self.devices.clear();
    }
}

// WSL's Mesa dzn Vulkan translation is not a conformant native Vulkan
// implementation. A Windows-hosted --wsl guest still uses the real DX12 broker.
// Refuse the Linux-hosted WSL lane before entering a driver which may crash on teardown.
fn linux_wsl() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|release| release.to_ascii_lowercase().contains("microsoft"))
            .unwrap_or_else(|_| std::env::var_os("WSL_INTEROP").is_some())
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}
fn backend_choice(code: i64) -> Option<wgpu::Backends> {
    use wgpu::Backends as B;
    match code {
        0 if cfg!(target_os = "windows") => Some(B::DX12),
        0 if cfg!(target_os = "linux") => Some(B::VULKAN),
        0 if cfg!(target_os = "macos") => Some(B::METAL),
        1 if cfg!(target_os = "windows") => Some(B::DX12),
        2 if cfg!(any(target_os = "linux", target_os = "windows")) => Some(B::VULKAN),
        3 if cfg!(target_os = "macos") => Some(B::METAL),
        _ => None,
    }
}
fn backend_code(backend: wgpu::Backend) -> i64 {
    match backend {
        wgpu::Backend::Dx12 => 1,
        wgpu::Backend::Vulkan => 2,
        wgpu::Backend::Metal => 3,
        _ => 0,
    }
}
fn device_type(ty: wgpu::DeviceType) -> i64 {
    match ty {
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::DiscreteGpu => 2,
        wgpu::DeviceType::VirtualGpu => 3,
        _ => 0,
    }
}
fn hardware(adapter: &wgpu::Adapter) -> bool {
    let info = adapter.get_info();
    // Do not select WARP, lavapipe/llvmpipe, SwiftShader, or an unknown CPU lane.
    // Virtual GPUs are reported explicitly; the underlying host cannot be inferred.
    let name = info.name.to_ascii_lowercase();
    let software = [
        "llvmpipe",
        "lavapipe",
        "swiftshader",
        "microsoft basic render",
        "warp",
        "software rasterizer",
    ]
    .iter()
    .any(|marker| name.contains(marker));
    !software && device_type(info.device_type) != 0 && backend_code(info.backend) != 0
}
fn bank_range(bank: &[u8], offset: i64, len: i64) -> Result<Range<usize>, String> {
    let start = usize::try_from(offset).map_err(|_| "gpu: invalid bank offset")?;
    let len = usize::try_from(len).map_err(|_| "gpu: invalid bank length")?;
    let end = start
        .checked_add(len)
        .filter(|&end| end <= bank.len())
        .ok_or("gpu: bank range out of bounds")?;
    Ok(start..end)
}
fn gpu_range(size: u64, offset: i64, len: i64) -> Option<(u64, u64)> {
    let offset = u64::try_from(offset).ok()?;
    let len = u64::try_from(len).ok()?;
    if offset % 4 != 0 || len % 4 != 0 || offset.checked_add(len)? > size {
        return None;
    }
    Some((offset, len))
}
fn words<const N: usize>(bank: &[u8], offset: i64, len: i64) -> Result<[i64; N], String> {
    if len != N as i64 * 8 {
        return Err(format!("gpu: descriptor requires {} bytes", N * 8));
    }
    let r = bank_range(bank, offset, len)?;
    Ok(std::array::from_fn(|i| {
        i64::from_le_bytes(
            bank[r.start + i * 8..r.start + i * 8 + 8]
                .try_into()
                .expect("length checked"),
        )
    }))
}
fn positive(n: i64) -> Option<u64> {
    u64::try_from(n).ok().filter(|&n| n > 0)
}
fn out_text(bank: &mut [u8], offset: i64, capacity: i64, text: &str) -> Result<i64, String> {
    let dest = bank_range(bank, offset, capacity)?;
    if text.len() > dest.len() {
        return Ok(TOO_SMALL);
    }
    bank[dest.start..dest.start + text.len()].copy_from_slice(text.as_bytes());
    Ok(text.len() as i64)
}
fn binding(buffer: &wgpu::Buffer, size: u64) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
        buffer,
        offset: 0,
        size: NonZeroU64::new(size),
    })
}

impl Context {
    fn healthy(&self) -> bool {
        !self.failed.load(Ordering::Acquire)
    }
    fn checked<T>(&self, f: impl FnOnce() -> T) -> Result<T, i64> {
        if !self.healthy() {
            return Err(DEVICE_ERROR);
        }
        self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let value = f();
        let validation = pollster::block_on(self.device.pop_error_scope());
        let oom = pollster::block_on(self.device.pop_error_scope());
        if validation.is_some() || oom.is_some() || !self.healthy() {
            Err(DEVICE_ERROR)
        } else {
            Ok(value)
        }
    }
    fn wait(&self, timeout: u64) -> i64 {
        if !self.healthy() {
            return DEVICE_ERROR;
        }
        let (tx, rx) = mpsc::channel();
        self.queue.on_submitted_work_done(move || {
            let _ = tx.send(());
        });
        let end = Instant::now() + Duration::from_millis(timeout);
        loop {
            self.device.poll(wgpu::Maintain::Poll);
            if !self.healthy() {
                return DEVICE_ERROR;
            }
            if rx.try_recv().is_ok() {
                self.mark_drained();
                return 0;
            }
            if Instant::now() >= end {
                return TIMEOUT;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
    // The invocation-local gateway serializes submissions and explicit waits.
    // A delayed completion callback must never rewind a more recent readback.
    fn pending(&self) -> u64 {
        let submitted = self.submitted.load(Ordering::Acquire);
        submitted.saturating_sub(self.completed.load(Ordering::Acquire))
    }
    fn mark_drained(&self) {
        self.completed
            .fetch_max(self.submitted.load(Ordering::Acquire), Ordering::Release);
    }
    // Bound staging memory without draining the entire queue. The CPU can
    // prepare another batch as soon as the oldest batch has finished.
    fn queue_slot(&self) -> Result<(), i64> {
        if !self.healthy() {
            return Err(DEVICE_ERROR);
        }
        if self.pending() < MAX_PENDING {
            return Ok(());
        }
        let end = Instant::now() + Duration::from_millis(WAIT_MS);
        loop {
            let idle = self.device.poll(wgpu::Maintain::Poll).is_queue_empty();
            if !self.healthy() {
                return Err(DEVICE_ERROR);
            }
            if idle {
                self.mark_drained();
            }
            if self.pending() < MAX_PENDING {
                break;
            }
            if Instant::now() >= end {
                return Err(TIMEOUT);
            }
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }
    fn submit(&self, commands: impl IntoIterator<Item = wgpu::CommandBuffer>) {
        self.queue.submit(commands);
        let serial = self.submitted.fetch_add(1, Ordering::AcqRel) + 1;
        if serial.is_multiple_of(BATCH) {
            let completed = Arc::clone(&self.completed);
            self.queue.on_submitted_work_done(move || {
                completed.fetch_max(serial, Ordering::Release);
            });
        }
    }
    fn pipeline(&mut self, key: i64) -> Result<&wgpu::ComputePipeline, i64> {
        if !self.pipelines.contains_key(&key) {
            let src = match key {
                930 => binary_shader("+"),
                931 => binary_shader("*"),
                932 => binary_shader("-"),
                933 => binary_shader("/"),
                938 => MATRIX_SHADER.to_owned(),
                _ => return Err(INVALID),
            };
            let pipeline = self.checked(|| {
                let module = self
                    .device
                    .create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("Mikasa fixed GPU compute"),
                        source: wgpu::ShaderSource::Wgsl(src.into()),
                    });
                self.device
                    .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                        label: Some("Mikasa fixed GPU pipeline"),
                        layout: None,
                        module: &module,
                        entry_point: "main",
                    })
            })?;
            self.pipelines.insert(key, pipeline);
        }
        Ok(&self.pipelines[&key])
    }
}
fn binary_shader(operator: &str) -> String {
    format!(
        r#"
@group(0) @binding(0) var<storage,read> lhs: array<f32>;
@group(0) @binding(1) var<storage,read> rhs: array<f32>;
@group(0) @binding(2) var<storage,read_write> result: array<f32>;
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {{
    let i=id.x;
    if (i<arrayLength(&lhs) && i<arrayLength(&rhs) && i<arrayLength(&result)) {{
        result[i]=lhs[i] {operator} rhs[i];
    }}
}}
"#
    )
}
const MATRIX_SHADER: &str = r#"
struct Shape { rows:u32, inner:u32, cols:u32, padding:u32 }
@group(0) @binding(0) var<storage,read> lhs:array<f32>;
@group(0) @binding(1) var<storage,read> rhs:array<f32>;
@group(0) @binding(2) var<storage,read_write> result:array<f32>;
@group(0) @binding(3) var<uniform> shape:Shape;
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3<u32>) {
    let row=id.y;
    let col=id.x;
    if(row>=shape.rows || col>=shape.cols){return;}
    var sum=0.0;
    for(var k=0u;k<shape.inner;k=k+1u){
        sum=sum+lhs[row*shape.inner+k]*rhs[k*shape.cols+col];
    }
    result[row*shape.cols+col]=sum;
}
"#;

impl GpuState {
    fn id(&mut self) -> Option<i64> {
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
    fn refresh(&mut self, choice: i64) -> i64 {
        if !self.devices.is_empty() || !self.buffers.is_empty() {
            return LIMIT;
        }
        if linux_wsl() {
            return UNSUPPORTED;
        }
        let Some(backends) = backend_choice(choice) else {
            return UNSUPPORTED;
        };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let mut adapters: Vec<_> = instance
            .enumerate_adapters(backends)
            .into_iter()
            .filter(hardware)
            .collect();
        adapters.sort_by_key(|a| {
            let i = a.get_info();
            // Prefer hardware discrete, then integrated, then explicitly identified virtual device.
            let rank = match device_type(i.device_type) {
                2 => 0,
                1 => 1,
                _ => 2,
            };
            (rank, i.vendor, i.device, i.name)
        });
        adapters.truncate(MAX_ADAPTERS);
        let count = adapters.len() as i64;
        self.adapters = Some(AdapterSet {
            _instance: instance,
            adapters,
        });
        count
    }
    fn count(&mut self) -> i64 {
        if let Some(set) = &self.adapters {
            set.adapters.len() as i64
        } else {
            self.refresh(0)
        }
    }
    fn adapter(&mut self, index: i64) -> Result<&wgpu::Adapter, i64> {
        let n = self.count();
        if n < 0 {
            return Err(n);
        }
        let i = usize::try_from(index).map_err(|_| NOT_FOUND)?;
        self.adapters
            .as_ref()
            .and_then(|s| s.adapters.get(i))
            .ok_or(NOT_FOUND)
    }
    fn open(&mut self, index: i64) -> i64 {
        if self.devices.len() >= MAX_DEVICES {
            return LIMIT;
        }
        let adapter = match self.adapter(index) {
            Ok(a) => a,
            Err(e) => return e,
        };
        // Request only the feature-free limits that the physical adapter advertises.
        // The service imposes separate much smaller bounds on allocations and dispatches.
        let required_limits = adapter.limits();
        if required_limits.max_storage_buffers_per_shader_stage < 3
            || required_limits.max_compute_invocations_per_workgroup < 64
            || required_limits.max_compute_workgroup_size_x < 64
            || required_limits.max_compute_workgroup_size_y < 8
        {
            return UNSUPPORTED;
        }
        let desc = wgpu::DeviceDescriptor {
            label: Some("Mikasa GPU device"),
            required_features: wgpu::Features::empty(),
            required_limits,
        };
        let (device, queue) = match pollster::block_on(adapter.request_device(&desc, None)) {
            Ok(pair) => pair,
            Err(_) => return DEVICE_ERROR,
        };
        let failed = Arc::new(AtomicBool::new(false));
        let x = failed.clone();
        device.on_uncaptured_error(Box::new(move |_error| {
            x.store(true, Ordering::Release);
        }));
        let x = failed.clone();
        device.set_device_lost_callback(move |_, _| {
            x.store(true, Ordering::Release);
        });
        let Some(id) = self.id() else { return LIMIT };
        self.devices.insert(
            id,
            Context {
                device,
                queue,
                adapter: index,
                failed,
                submitted: AtomicU64::new(0),
                completed: Arc::new(AtomicU64::new(0)),
                pipelines: HashMap::new(),
            },
        );
        id
    }
    fn allocate(&mut self, device: i64, size: i64) -> i64 {
        let Some(n) = positive(size) else {
            return INVALID;
        };
        if n % 4 != 0 {
            return INVALID;
        }
        if n > MAX_BUFFER
            || self.buffers.len() >= MAX_BUFFERS
            || self
                .bytes
                .checked_add(n)
                .is_none_or(|total| total > MAX_BYTES)
        {
            return LIMIT;
        }
        let Some(ctx) = self.devices.get(&device) else {
            return STALE;
        };
        let limits = ctx.device.limits();
        if n > limits.max_buffer_size || n > u64::from(limits.max_storage_buffer_binding_size) {
            return LIMIT;
        }
        let buffer = match ctx.checked(|| {
            ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Mikasa GPU storage"),
                size: n,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        }) {
            Ok(b) => b,
            Err(e) => return e,
        };
        let Some(id) = self.id() else { return LIMIT };
        self.buffers.insert(
            id,
            Storage {
                device,
                buffer,
                size: n,
            },
        );
        self.bytes += n;
        id
    }
    fn upload(
        &self,
        id: i64,
        gpu_offset: i64,
        bank_offset: i64,
        len: i64,
        bank: &[u8],
    ) -> Result<i64, String> {
        let range = bank_range(bank, bank_offset, len)?;
        let Some(storage) = self.buffers.get(&id) else {
            return Ok(STALE);
        };
        let Some((offset, size)) = gpu_range(storage.size, gpu_offset, len) else {
            return Ok(INVALID);
        };
        let Some(ctx) = self.devices.get(&storage.device) else {
            return Ok(STALE);
        };
        if !ctx.healthy() {
            return Ok(DEVICE_ERROR);
        }
        if size == 0 {
            return Ok(0);
        }
        if let Err(e) = ctx.queue_slot() {
            return Ok(e);
        }
        Ok(
            match ctx.checked(|| {
                ctx.queue
                    .write_buffer(&storage.buffer, offset, &bank[range]);
                ctx.submit([]);
            }) {
                Ok(()) => len,
                Err(e) => e,
            },
        )
    }
    fn download(
        &self,
        id: i64,
        gpu_offset: i64,
        bank_offset: i64,
        len: i64,
        bank: &mut [u8],
    ) -> Result<i64, String> {
        let range = bank_range(bank, bank_offset, len)?;
        let Some(storage) = self.buffers.get(&id) else {
            return Ok(STALE);
        };
        let Some((offset, size)) = gpu_range(storage.size, gpu_offset, len) else {
            return Ok(INVALID);
        };
        let Some(ctx) = self.devices.get(&storage.device) else {
            return Ok(STALE);
        };
        if !ctx.healthy() {
            return Ok(DEVICE_ERROR);
        }
        if size == 0 {
            return Ok(0);
        }
        if let Err(e) = ctx.queue_slot() {
            return Ok(e);
        }
        let staging = match ctx.checked(|| {
            let staging = ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Mikasa GPU readback"),
                size,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut encoder = ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Mikasa GPU download"),
                });
            encoder.copy_buffer_to_buffer(&storage.buffer, offset, &staging, 0, size);
            ctx.submit([encoder.finish()]);
            staging
        }) {
            Ok(s) => s,
            Err(e) => return Ok(e),
        };
        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |status| {
            let _ = tx.send(status);
        });
        let end = Instant::now() + Duration::from_millis(WAIT_MS);
        loop {
            ctx.device.poll(wgpu::Maintain::Poll);
            if !ctx.healthy() {
                return Ok(DEVICE_ERROR);
            }
            match rx.try_recv() {
                Ok(Ok(())) => break,
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => return Ok(DEVICE_ERROR),
                Err(mpsc::TryRecvError::Empty) => {}
            }
            if Instant::now() >= end {
                return Ok(TIMEOUT);
            }
            thread::sleep(Duration::from_millis(1));
        }
        {
            let view = slice.get_mapped_range();
            bank[range].copy_from_slice(&view);
        }
        staging.unmap();
        ctx.mark_drained();
        Ok(len)
    }
    fn copy(&self, a: i64, b: i64, len: i64) -> i64 {
        let (Some(src), Some(dst)) = (self.buffers.get(&a), self.buffers.get(&b)) else {
            return STALE;
        };
        if src.device != dst.device {
            return STALE;
        }
        let Some((_, size)) = gpu_range(src.size, 0, len) else {
            return INVALID;
        };
        if gpu_range(dst.size, 0, len).is_none() {
            return INVALID;
        }
        let ctx = &self.devices[&src.device];
        if !ctx.healthy() {
            return DEVICE_ERROR;
        }
        if size == 0 || a == b {
            return len;
        }
        if let Err(e) = ctx.queue_slot() {
            return e;
        }
        match ctx.checked(|| {
            let mut e = ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Mikasa GPU copy"),
                });
            e.copy_buffer_to_buffer(&src.buffer, 0, &dst.buffer, 0, size);
            ctx.submit([e.finish()]);
        }) {
            Ok(()) => len,
            Err(e) => e,
        }
    }
    fn elementwise(&mut self, key: i64, a: i64, b: i64, out: i64, n: i64) -> i64 {
        let (Some(a_buf), Some(b_buf), Some(c_buf)) = (
            self.buffers.get(&a),
            self.buffers.get(&b),
            self.buffers.get(&out),
        ) else {
            return STALE;
        };
        if a_buf.device != b_buf.device || a_buf.device != c_buf.device {
            return STALE;
        }
        // Storage read/write alias violates WebGPU binding rules.
        if out == a || out == b {
            return INVALID;
        }
        let Ok(n64) = u64::try_from(n) else {
            return INVALID;
        };
        let Some(size) = n64.checked_mul(4) else {
            return INVALID;
        };
        if size > a_buf.size || size > b_buf.size || size > c_buf.size {
            return INVALID;
        }
        let ctx = self
            .devices
            .get_mut(&a_buf.device)
            .expect("live storage has a live device");
        if !ctx.healthy() {
            return DEVICE_ERROR;
        }
        if n == 0 {
            return 0;
        }
        let groups = n64.div_ceil(64);
        if groups > u64::from(ctx.device.limits().max_compute_workgroups_per_dimension) {
            return LIMIT;
        }
        if let Err(e) = ctx.pipeline(key) {
            return e;
        }
        let pipeline = &ctx.pipelines[&key];
        if let Err(e) = ctx.queue_slot() {
            return e;
        }
        match ctx.checked(|| {
            let group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Mikasa GPU vector bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: binding(&a_buf.buffer, size),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: binding(&b_buf.buffer, size),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: binding(&c_buf.buffer, size),
                    },
                ],
            });
            let mut e = ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Mikasa GPU vector compute"),
                });
            {
                let mut pass = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Mikasa GPU vector pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(groups as u32, 1, 1);
            }
            ctx.submit([e.finish()]);
        }) {
            Ok(()) => n,
            Err(e) => e,
        }
    }
    fn matmul(&mut self, [a, b, out, rows, inner, cols]: [i64; 6]) -> i64 {
        let (Some(a_buf), Some(b_buf), Some(c_buf)) = (
            self.buffers.get(&a),
            self.buffers.get(&b),
            self.buffers.get(&out),
        ) else {
            return STALE;
        };
        if a_buf.device != b_buf.device || a_buf.device != c_buf.device {
            return STALE;
        }
        if out == a || out == b {
            return INVALID;
        }
        let (Some(r), Some(k), Some(c)) = (positive(rows), positive(inner), positive(cols)) else {
            return INVALID;
        };
        let Some(work) = r.checked_mul(k).and_then(|v| v.checked_mul(c)) else {
            return LIMIT;
        };
        if work > MAX_PRODUCTS {
            return LIMIT;
        }
        // Positive dimensions and work bound make all pair products and u32 shader offsets safe.
        let (asize, bsize, csize) = (4 * r * k, 4 * k * c, 4 * r * c);
        if asize > a_buf.size || bsize > b_buf.size || csize > c_buf.size {
            return INVALID;
        }
        let ctx = self
            .devices
            .get_mut(&a_buf.device)
            .expect("live storage has a live device");
        let (gx, gy) = (c.div_ceil(8), r.div_ceil(8));
        let max = u64::from(ctx.device.limits().max_compute_workgroups_per_dimension);
        if gx > max || gy > max {
            return LIMIT;
        }
        if let Err(e) = ctx.pipeline(938) {
            return e;
        }
        let pipeline = &ctx.pipelines[&938];
        if let Err(e) = ctx.queue_slot() {
            return e;
        }
        match ctx.checked(|| {
            let words = [r as u32, k as u32, c as u32, 0];
            let mut shape = [0u8; 16];
            for (i, w) in words.iter().enumerate() {
                shape[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
            }
            let uniform = ctx
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Mikasa GPU matrix shape"),
                    contents: &shape,
                    usage: wgpu::BufferUsages::UNIFORM,
                });
            let group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Mikasa GPU matrix bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: binding(&a_buf.buffer, asize),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: binding(&b_buf.buffer, bsize),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: binding(&c_buf.buffer, csize),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            });
            let mut e = ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Mikasa GPU matrix compute"),
                });
            {
                let mut pass = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Mikasa GPU matrix pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(gx as u32, gy as u32, 1);
            }
            ctx.submit([e.finish()]);
        }) {
            Ok(()) => (r * c) as i64,
            Err(e) => e,
        }
    }
    pub(super) fn invoke(
        &mut self,
        op: i64,
        [a, b, c, d]: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        Ok(match op {
            920 if b == 0 && c == 0 && d == 0 => self.refresh(a),
            921 if a == 0 && b == 0 && c == 0 && d == 0 => self.count(),
            922 | 939 if d == 0 => {
                let adapter = match self.adapter(a) {
                    Ok(v) => v,
                    Err(e) => return Ok(e),
                };
                let info = adapter.get_info();
                return out_text(
                    bank,
                    b,
                    c,
                    if op == 922 {
                        &info.name
                    } else {
                        &info.driver_info
                    },
                );
            }
            923 if c == 0 && d == 0 => {
                let adapter = match self.adapter(a) {
                    Ok(v) => v,
                    Err(e) => return Ok(e),
                };
                let i = adapter.get_info();
                let l = adapter.limits();
                match b {
                    0 => i64::from(i.vendor),
                    1 => i64::from(i.device),
                    2 => backend_code(i.backend),
                    3 => device_type(i.device_type),
                    4 => i64::try_from(l.max_buffer_size).unwrap_or(i64::MAX),
                    5 => i64::from(l.max_storage_buffer_binding_size),
                    6 => i64::from(l.max_compute_workgroups_per_dimension),
                    7 => i64::from(l.max_compute_invocations_per_workgroup),
                    _ => INVALID,
                }
            }
            924 if b == 0 && c == 0 && d == 0 => self.open(a),
            925 if b == 0 && c == 0 && d == 0 => {
                if self.buffers.values().any(|v| v.device == a) {
                    LIMIT
                } else if let Some(ctx) = self.devices.remove(&a) {
                    ctx.device.destroy();
                    0
                } else {
                    STALE
                }
            }
            926 if c == 0 && d == 0 => self.allocate(a, b),
            927 => return self.upload(a, b, c, d, bank),
            928 => return self.download(a, b, c, d, bank),
            929 if b == 0 && c == 0 && d == 0 => {
                if let Some(storage) = self.buffers.get(&a) {
                    let ctx = &self.devices[&storage.device];
                    if ctx.healthy() && ctx.pending() > 0 {
                        let status = ctx.wait(WAIT_MS);
                        if status == TIMEOUT {
                            return Ok(TIMEOUT);
                        }
                    }
                }
                if let Some(storage) = self.buffers.remove(&a) {
                    self.bytes -= storage.size;
                    storage.buffer.destroy();
                    0
                } else {
                    STALE
                }
            }
            930..=933 => self.elementwise(op, a, b, c, d),
            934 if d == 0 => self.copy(a, b, c),
            935 if c == 0 && d == 0 => {
                if !(1..=WAIT_MS as i64).contains(&b) {
                    INVALID
                } else if let Some(ctx) = self.devices.get(&a) {
                    ctx.wait(b as u64)
                } else {
                    STALE
                }
            }
            936 if b == 0 && c == 0 && d == 0 => self.buffers.get(&a).map_or(STALE, |v| {
                if self.devices.get(&v.device).is_some_and(Context::healthy) {
                    v.size as i64
                } else {
                    DEVICE_ERROR
                }
            }),
            937 if b == 0 && c == 0 && d == 0 => self.devices.get(&a).map_or(STALE, |v| {
                if v.healthy() {
                    v.adapter
                } else {
                    DEVICE_ERROR
                }
            }),
            938 if c == 0 && d == 0 => self.matmul(words::<6>(bank, a, b)?),
            920..=939 => INVALID,
            _ => return Err("gpu: unknown operation".into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_ranges_and_stale_handles_without_gpu() {
        assert_eq!(gpu_range(16, 4, 12), Some((4, 12)));
        assert!(gpu_range(16, 2, 4).is_none());
        assert!(gpu_range(16, 8, 12).is_none());
        assert!(gpu_range(16, -1, 0).is_none());
        let mut gpu = GpuState::default();
        let mut bank = vec![0; 64];
        assert!(gpu.invoke(927, [1, 0, 63, 4], &mut bank).is_err());
        assert_eq!(gpu.invoke(926, [99, 4, 0, 0], &mut bank).unwrap(), STALE);
        assert_eq!(gpu.invoke(926, [99, 3, 0, 0], &mut bank).unwrap(), INVALID);
        assert_eq!(gpu.invoke(929, [99, 0, 0, 0], &mut bank).unwrap(), STALE);
        assert_eq!(
            gpu.invoke(935, [99, 10001, 0, 0], &mut bank).unwrap(),
            INVALID
        );
    }
    #[test]
    fn real_hardware_vector_matrix_and_lifetimes() {
        let mut gpu = GpuState::default();
        let mut bank = vec![0; 256];
        let n = gpu.invoke(920, [0, 0, 0, 0], &mut bank).unwrap();
        assert!(n >= 0 || n == UNSUPPORTED);
        if n <= 0 {
            eprintln!("GPU test skipped: no supported hardware adapter");
            return;
        }
        let meta = gpu.invoke(922, [0, 0, 128, 0], &mut bank).unwrap();
        assert!(meta > 0);
        eprintln!(
            "GPU hardware: {}",
            std::str::from_utf8(&bank[..meta as usize]).unwrap()
        );
        assert!(gpu.invoke(923, [0, 3, 0, 0], &mut bank).unwrap() > 0);
        let dev = gpu.invoke(924, [0, 0, 0, 0], &mut bank).unwrap();
        assert!(dev > 0);
        let a = gpu.invoke(926, [dev, 16, 0, 0], &mut bank).unwrap();
        assert!(a > 0);
        let b = gpu.invoke(926, [dev, 16, 0, 0], &mut bank).unwrap();
        assert!(b > 0);
        let c = gpu.invoke(926, [dev, 16, 0, 0], &mut bank).unwrap();
        assert!(c > 0);
        for (i, v) in [1f32, 2., 3., 4., 5., 6., 7., 8.].iter().enumerate() {
            bank[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        assert_eq!(gpu.invoke(927, [a, 0, 0, 16], &mut bank).unwrap(), 16);
        assert_eq!(gpu.invoke(927, [b, 0, 16, 16], &mut bank).unwrap(), 16);
        assert_eq!(gpu.invoke(930, [a, b, c, 4], &mut bank).unwrap(), 4);
        assert_eq!(gpu.invoke(928, [c, 0, 32, 16], &mut bank).unwrap(), 16);
        let decode =
            |bank: &[u8], at: usize| f32::from_le_bytes(bank[at..at + 4].try_into().unwrap());
        assert_eq!(
            (0..4)
                .map(|i| decode(&bank, 32 + i * 4))
                .collect::<Vec<_>>(),
            [6., 8., 10., 12.]
        );
        for (op, expected) in [
            (931, [5., 12., 21., 32.]),
            (932, [-4., -4., -4., -4.]),
            (933, [0.2, 1. / 3., 3. / 7., 0.5]),
        ] {
            assert_eq!(gpu.invoke(op, [a, b, c, 4], &mut bank).unwrap(), 4);
            assert_eq!(gpu.invoke(928, [c, 0, 32, 16], &mut bank).unwrap(), 16);
            for (i, expected) in expected.iter().enumerate() {
                assert!((decode(&bank, 32 + i * 4) - expected).abs() < 1e-6)
            }
        }
        for (i, v) in [a, b, c, 2, 2, 2].iter().enumerate() {
            bank[64 + i * 8..72 + i * 8].copy_from_slice(&v.to_le_bytes());
        }
        assert_eq!(gpu.invoke(938, [64, 48, 0, 0], &mut bank).unwrap(), 4);
        assert_eq!(gpu.invoke(928, [c, 0, 32, 16], &mut bank).unwrap(), 16);
        assert_eq!(
            (0..4)
                .map(|i| decode(&bank, 32 + i * 4))
                .collect::<Vec<_>>(),
            [19., 22., 43., 50.]
        );
        assert_eq!(gpu.invoke(930, [a, b, a, 4], &mut bank).unwrap(), INVALID);
        assert_eq!(gpu.invoke(925, [dev, 0, 0, 0], &mut bank).unwrap(), LIMIT);
        for _ in 0..(MAX_PENDING * 4 + 2) {
            assert_eq!(gpu.invoke(930, [a, b, c, 4], &mut bank).unwrap(), 4);
            assert!(gpu.devices[&dev].pending() <= MAX_PENDING);
        }
        let ctx = &gpu.devices[&dev];
        assert!(ctx.completed.load(Ordering::Acquire) >= MAX_PENDING * 3);
        assert_eq!(gpu.invoke(928, [c, 0, 32, 16], &mut bank).unwrap(), 16);
        assert_eq!(gpu.devices[&dev].pending(), 0);
        assert_eq!(decode(&bank, 32), 6.);
        assert_eq!(gpu.invoke(930, [a, b, c, 4], &mut bank).unwrap(), 4);

        for id in [a, b, c] {
            assert_eq!(gpu.invoke(929, [id, 0, 0, 0], &mut bank).unwrap(), 0);
        }
        assert_eq!(gpu.invoke(936, [c, 0, 0, 0], &mut bank).unwrap(), STALE);
        assert_eq!(gpu.invoke(925, [dev, 0, 0, 0], &mut bank).unwrap(), 0);
    }
}
