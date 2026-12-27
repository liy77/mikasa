# @gpu: native GPU selection and compute

[Português (Brasil)](../pt-br/native_services_gpu.md)

`@gpu` exposes bounded, real hardware GPU enumeration, selected-device queues, buffers and fixed computational kernels through Astra's native service runtime. It uses wgpu 0.19.4 with native DX12/Vulkan/Metal implementations and validated WGSL. It does not invoke CPU math as a replacement, modify drivers or change system power/display settings.

## Choose an adapter

| Backend selector / metadata | Value |
| --- | --- |
| Default selector | 0: DX12 on Windows, Vulkan on Linux, Metal on macOS |
| Explicit backend | 1 DX12 (Windows), 2 Vulkan (Windows/Linux), 3 Metal (macOS) |
| Device type | 1 integrated, 2 discrete, 3 virtual GPU |

Enumerate with `gpu_refresh(backend)` or `GpuAdapter::refresh(backend)`; 0 chooses the platform-native policy, not a software fallback. The returned count may be zero when no supported hardware is exposed. CPU and unknown adapters, and known software renderer names (WARP, llvmpipe, lavapipe, SwiftShader, Microsoft Basic Render), are excluded. Virtual GPUs are reported explicitly; the runtime cannot infer the physical machine behind a virtual GPU. Adapter indices are zero-based and stable only until refresh. Refresh fails while devices or GPU buffers are open. Adapters are sorted with discrete GPUs first, then integrated and virtual GPUs, and by vendor/device/name. Choose an index after inspecting its name, numeric vendor/device IDs, backend and type; no process-global default GPU or OS setting is modified. Enumeration identifies backend entries, not physical serial numbers: two entries can have identical names and IDs (for example, duplicate exposure by the driver or identical cards). They remain selectable by index; the count is not a deduplicated count of physical boards.

`gpu_count()` lazily enumerates the default backend if required. Adapter limits describe the driver's capabilities, not free VRAM or a promise that the service exposes every feature. Driver description can be empty if the backend does not supply it.

## Managed classes (recommended)

- **GpuAdapter**: static `refresh(backend:int)->int`, `count()->int`, `at(index:int)->GpuAdapter`. Methods `valid()->bool`, `name(output:Buffer)->int`, `driver(output:Buffer)->int`, `vendor()->int`, `device_id()->int`, `backend()->int`, `kind()->int`, `max_buffer_bytes()->int`, `max_storage_binding_bytes()->int`, `max_workgroups()->int`, `max_invocations()->int`, `open()->GpuDevice`. Name/driver writes UTF-8 bytes into a user-allocated Buffer and returns byte count (no terminator).
- **GpuDevice**: static `open(index:int)->GpuDevice` or open from an adapter; `status()->int`, `valid()->bool`, `adapter()->GpuAdapter`, `alloc(bytes:int)->GpuBuffer`, `wait(timeout_ms:int)->int`, `close()->int`. Context belongs to the chosen adapter. Check status/valid before allocating.
- **GpuBuffer**: `status()->int`, `valid()->bool`, `length()->int` in bytes, `upload(data:Buffer,offset:int)->int`, `download(output:Buffer,offset:int)->int`, `copy_to(target:GpuBuffer,bytes:int)->int`, `add_f32`, `mul_f32`, `sub_f32`, `div_f32` all with `(other:GpuBuffer,output:GpuBuffer,count:int)->int`, `matmul_f32(other:GpuBuffer,output:GpuBuffer,rows:int,inner:int,cols:int)->int`, `free()->int`. Input/output host Buffer lengths are the transfer lengths. GPU allocations are separate device memory, not aliases of host Buffer memory.

The easy functions `gpu_name_into(index:int,output:Buffer)`, `gpu_driver_into(index:int,output:Buffer)`, `gpu_upload_from(handle:int,gpu_offset:int,data:Buffer)`, `gpu_download_into(handle:int,gpu_offset:int,output:Buffer)` and `gpu_matmul_buffers(left:int,right:int,output:int,rows:int,inner:int,cols:int)` return the same integer status/size without constructing classes. Use the [Buffer guide](native_services_buffer.md) for host allocations and the [math guide](native-math.md) for creating f32 host data.

GpuDevice and GpuBuffer store execution-local handle IDs. Assigning a class copies the ID, not the GPU resource. Free/close invalidates every alias; release GPU buffers before closing their device. Handles are never reused within an execution. Invalid constructor statuses are retained in the object; do not continue if `valid()` is false.

```mika
import { GpuAdapter, GpuDevice, GpuBuffer } from @gpu
import { alloc_f32, set_f32, get_f32 } from @math

func main() {
    count = GpuAdapter::refresh(0)
    if count <= 0 {
        println("GPU unavailable")
        return
    }
    adapter = GpuAdapter::at(0)
    device = adapter.open()
    if !device.valid() { println(device.status()); return }
    a = device.alloc(4)
    b = device.alloc(4)
    result = device.alloc(4)
    if !(a.valid() && b.valid() && result.valid()) {
        println("GPU allocation failed")
        if a.valid() { a.free() }
        if b.valid() { b.free() }
        if result.valid() { result.free() }
        device.close()
        return
    }
    x = alloc_f32(1)
    y = alloc_f32(1)
    z = alloc_f32(1)
    p: f32 = 3.0
    q: f32 = 4.0
    expected: f32 = 7.0
    set_f32(x,0,p)
    set_f32(y,0,q)
    if a.upload(x,0) == 4 && b.upload(y,0) == 4 {
        if a.add_f32(b,result,1) == 1 {
            if result.download(z,0) == 4 { println(get_f32(z,0) == expected) }
        }
    }
    a.free()
    b.free()
    result.free()
    device.close()
    x.free()
    y.free()
    z.free()
}
```

Expected output on hardware: true. On a machine with no supported GPU the example prints GPU unavailable and performs no compute. [Full GPU integration example](../../examples/native/gpu.mika) also verifies real matrix multiplication, rejects hazardous aliases and checks explicit cleanup.

## Raw ABI (advanced)

All arguments and results are signed int except managed objects. Offsets and sizes in host memory are explicit byte ranges in the checked direct area and live managed pool.

| Op | Function (all return int) | Success |
| --- | --- | --- |
| 920 | `gpu_refresh(backend: int)` | hardware adapter count |
| 921 | `gpu_count()` | current adapter count |
| 922 | `gpu_name(index: int, output: int, capacity: int)` | UTF-8 bytes |
| 923 | `gpu_vendor(index: int), gpu_device_id(index: int), gpu_backend(index: int), gpu_type(index: int)` | numeric metadata |
| 923 | `gpu_max_buffer(index: int), gpu_max_binding(index: int), gpu_max_workgroups(index: int), gpu_max_invocations(index: int)` | adapter capability limits |
| 924 | `gpu_open(index: int)` | positive device handle |
| 925 | `gpu_close(device: int)` | 0 |
| 926 | `gpu_alloc(device: int, bytes: int)` | positive GPU buffer handle |
| 927 | `gpu_upload(buffer: int, gpu_offset: int, data: int, length: int)` | bytes queued |
| 928 | `gpu_download(buffer: int, gpu_offset: int, output: int, capacity: int)` | bytes copied |
| 929 | `gpu_free(buffer: int)` | 0 |
| 930–933 | `gpu_add_f32(left: int, right: int, output: int, count: int), gpu_mul_f32(left: int, right: int, output: int, count: int), gpu_sub_f32(left: int, right: int, output: int, count: int), gpu_div_f32(left: int, right: int, output: int, count: int)` | elements queued |
| 934 | `gpu_copy(source: int, target: int, bytes: int)` | bytes queued |
| 935 | `gpu_wait(device: int, timeout_ms: int)` | 0 after completion |
| 936 | `gpu_size(buffer: int)` | buffer byte size |
| 937 | `gpu_adapter_index(device: int)` | adapter index |
| 938 | `gpu_matmul_f32(descriptor: int, length: int)` | result elements queued |
| 939 | `gpu_driver(index: int, output: int, capacity: int)` | driver information bytes |

The 938 descriptor is exactly 48 bytes containing six little-endian i64 values: left GPU buffer handle, right GPU buffer handle, output GPU buffer handle, rows, inner, cols. These are dense row-major matrices of f32. Dimensions are positive, left extent rows×inner and right extent inner×cols, output rows×cols. No transposition or implicit padding. Products are bounded to 16,777,216 multiply-add iterations per matrix submission. All buffers must belong to the same device. The output must be distinct from both inputs; two read-only inputs may alias. The same rule applies to elementwise operations. The complete required prefix of every GPU buffer is checked before dispatch.

GPU buffer transfers require GPU offsets and lengths divisible by four. Host byte offsets need not be aligned. Copy operates on prefixes starting at zero; copying a buffer to itself is a validated no-op. Buffers are zero-initialized by WebGPU security semantics. Computation consumes/produces actual IEEE f32 values on the GPU; ordinary GPU floating-point rounding applies, not exact real arithmetic.

Upload/copy/compute return a count after queue submission. Successful readback waits for GPU completion and copies the bytes into the host bank only after mapping succeeds. `gpu_wait` waits on submitted operations for 1–10,000 ms. On timeout do not interpret unfinished output as a result; the driver may still be processing queued work. GPU execution, shader creation and driver calls are not guaranteed real-time or cancellable. The native service launcher timeout remains separately applicable. At most 32 submissions are tracked as pending per device; at the limit the next submission waits on the queue for up to 10 s. Freeing a buffer waits for pending work before returning capacity to the service accounting; timeout leaves the buffer live so the caller can retry.

## Errors and resource limits

| Result | Meaning |
| --- | --- |
| positive | valid handle, count or device metadata |
| 0 | successful empty operation, zero index/metadata, or no available adapter (count) |
| -1 | invalid arguments, alignment, dimensions, reserved fields or alias hazard |
| -2 | adapter index not present |
| -3 | backend unsupported on this host or adapter lacks required compute capabilities |
| -5 | driver/device failure, device lost, GPU validation or allocation failure |
| -6 | destination capacity too small for adapter text |
| -7 | stale handle or buffers on different devices |
| -8 | live resource/work limit, refresh while active, or close while GPU buffers live |
| -9 | readback or explicit wait timeout |
| runtime error | invalid physical host bank range or malformed matrix descriptor |

Up to 64 enumerated adapters, 8 open devices, 128 live buffers, 16 MiB per buffer, 64 MiB total requested GPU buffer capacity. Host-bank transfers must fit checked live ranges; the managed Buffer pool is 31 MiB shared. Additional driver allocations and resource usage are not reported as exact VRAM measurements. No arbitrary WGSL compilation, memory addresses, render surfaces, windows, graphics presentation, ray tracing, graphics driver control, or CPU fallback is exposed. GPU service access is host-effectful and unavailable in Pure and guarded lanes.

## Backends and verification

The same native runtime is used by Astra VM, ownership VM, Cranelift JIT and broker-backed native PE/ELF via `astra native-services`. The GPU resides on the host running the runtime broker; Windows `--wsl` ELF guest uses the Windows host's GPU, not the WSL guest's device enumeration. Bare Linux runtime selects Vulkan; macOS runtime selects Metal where compiled and supported (native PE/ELF is Windows/Linux only). A Linux runtime running directly inside WSL rejects GPU access with -3 before loading Vulkan: the dzn translation implementation is unstable in this environment and is not used as a GPU substitute. For an ELF guest in WSL, use the Windows native-services --wsl broker to reach actual DX12 hardware. Platform availability depends on actual driver support, and no software renderer is substituted.

The Windows native Rust runtime was tested on a real NVIDIA GeForce RTX 3060 via DX12 and explicitly selected Vulkan on Windows: binary f32 add/mul/sub/div and 2×2 row-major matrix multiply returned known values from GPU readback. No CPU numerical kernel was used. Linux/macOS hardware depends on the executing host; lack of an adapter is reported, not treated as GPU execution success. See [shared native services](native-services.md).
