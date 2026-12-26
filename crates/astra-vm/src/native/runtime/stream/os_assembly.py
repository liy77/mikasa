"""Assembly source for the checked byte-bank OS extensions (developer only).

Private Astra ABI: RAX/RCX for one/two scalar parameters; R8 points to
descending contiguous argument slots for 3+ parameters. Preserve RBP, RBX,
R12-R15. Calls to Win64 APIs reserve a 32-byte home area and align RSP.
The byte bank is at bank+16; only checked ranges address it. Extra private
storage starts after the bank and can never be indexed from Mikasa.
"""
# CAP is supplied by gen-native-stream-os.py from the Rust bank constant.
BANK = 16
PATH = CAP + BANK
ENV = PATH + 8192
TCP = ENV + 65536
UDP = TCP + 8
WSA = UDP + 8
# Per-connection handles store OS descriptor/handle + 1; 0 is unoccupied.
BLOCKS = {}

# Check a bank range, using RDX as remaining capacity (unsigned comparison).
def check(off, size):
    return f'''
    cmp {off}, {CAP}
    ja bad_buffer
    mov edx, {CAP}
    sub rdx, {off}
    cmp {size}, rdx
    ja bad_buffer
'''

def env_args():
    return f'''
    mov r9, [r8]
    mov r10, [r8-8]
    mov rax, [r8-16]
    mov rcx, [r8-24]
    lea r8, [rip+bank]
    {check("rax","rcx")}
    lea rdi, [r8+rax+{BANK}]
    {check("r9","r10")}
    test r10, r10
    jz .invalid
    cmp r10, 255
    ja .invalid
    lea r9, [r8+r9+{BANK}]
    xor eax, eax
.valid_name:
    mov dl, [r9+rax]
    test dl, dl
    jz .invalid
    cmp dl, 61
    je .invalid
    inc rax
    cmp rax, r10
    jb .valid_name
'''

BLOCKS['env_linux'] = env_args() + '''
    # Initial stack: argc, argv..., NULL, envp..., NULL.
    mov rax, [r8]
    mov rdx, [rax]
    lea r8, [rax+rdx*8+16]
.next:
    mov rsi, [r8]
    test rsi, rsi
    jz .missing
    xor eax, eax
.compare:
    mov dl, [rsi+rax]
    cmp dl, [r9+rax]
    jne .advance
    inc rax
    cmp rax, r10
    jb .compare
    cmp byte ptr [rsi+r10], 61
    je .value
.advance:
    add r8, 8
    jmp .next
.value:
    lea rsi, [rsi+r10+1]
    xor eax, eax
.length:
    cmp byte ptr [rsi+rax], 0
    je .copy
    cmp rax, rcx
    jae .small
    inc rax
    jmp .length
.copy:
    mov rdx, rax
    mov rcx, rax
    cld
    rep movsb
    mov rax, rdx
    ret
.missing: mov rax, -1
    ret
.small: mov rax, -2
    ret
.invalid: mov rax, -3
    ret
'''

BLOCKS['env_windows'] = env_args() + f'''
    # Convert a checked UTF-8 key to UTF-16 in private scratch.
    sub rsp, 120
    mov [rsp+64], rdi
    mov [rsp+72], rcx
    mov rsi, r8
    lea rax, [rsi+{PATH}]
    mov [rsp+32], rax
    mov qword ptr [rsp+40], 255
    mov r8, r9
    mov r9d, r10d
    mov ecx, 65001
    mov edx, 8
    call qword ptr [rip+imp_mb_to_wide]
    mov eax, eax
    test eax, eax
    jz .error
    mov word ptr [rsi+rax*2+{PATH}], 0
    xor ecx, ecx
    call qword ptr [rip+imp_set_last_error]
    lea rcx, [rsi+{PATH}]
    lea rdx, [rsi+{ENV}]
    mov r8d, 32768
    call qword ptr [rip+imp_get_environment]
    mov eax, eax
    test eax, eax
    jnz .nonempty
    call qword ptr [rip+imp_last_error]
    mov eax, eax
    cmp eax, 203
    je .missing
    test eax, eax
    jnz .error
    xor eax, eax
    jmp .done
.nonempty:
    cmp eax, 32768
    jae .small
    mov [rsp+96], eax
    # Query UTF-8 bytes first, so no partial value escapes on insufficient
    # capacity. WC_ERR_INVALID_CHARS rejects invalid UTF-16.
    mov ecx, 65001
    mov edx, 128
    lea r8, [rsi+{ENV}]
    mov r9d, eax
    mov qword ptr [rsp+32], 0
    mov qword ptr [rsp+40], 0
    mov qword ptr [rsp+48], 0
    mov qword ptr [rsp+56], 0
    call qword ptr [rip+imp_wide_to_mb]
    mov eax, eax
    test eax, eax
    jz .error
    cmp rax, [rsp+72]
    ja .small
    mov [rsp+104], eax
    mov ecx, 65001
    mov edx, 128
    lea r8, [rsi+{ENV}]
    mov r9d, [rsp+96]
    mov rax, [rsp+64]
    mov [rsp+32], rax
    mov eax, [rsp+104]
    mov [rsp+40], rax
    mov qword ptr [rsp+48], 0
    mov qword ptr [rsp+56], 0
    call qword ptr [rip+imp_wide_to_mb]
    mov eax, eax
    cmp eax, [rsp+104]
    jne .error
    jmp .done
.missing: mov rax, -1
    jmp .done
.small: mov rax, -2
    jmp .done
.error: mov rax, -3
.done:
    add rsp, 120
    ret
.invalid:
    mov rax, -3
    ret
'''

def path_args():
    return f'''
    lea r8, [rip+bank]
    {check("rax","rcx")}
    test rcx, rcx
    jz .invalid
    cmp rcx, 4095
    ja .invalid
    lea rsi, [r8+rax+{BANK}]
    xor eax, eax
.check_name:
    cmp byte ptr [rsi+rax], 0
    je .invalid
    inc rax
    cmp rax, rcx
    jb .check_name
'''

BLOCKS['process_linux'] = path_args() + f'''
    lea rdi, [r8+{PATH}]
    cld
    rep movsb
    mov byte ptr [rdi], 0

    # Explicit path, argv[0] only, inherited environment. A CLOEXEC error
    # pipe distinguishes exec failure from a successful child exit of 127.
    sub rsp, 64
    lea rdi, [rsp]
    mov esi, 0x80000
    mov eax, 293
    syscall
    test rax, rax
    js .done
    mov eax, 57
    syscall
    test rax, rax
    js .fork_failed
    jz .child
.parent:
    mov [rsp+8], rax
    mov edi, [rsp+4]
    mov eax, 3
    syscall
.wait:
    mov rdi, [rsp+8]
    lea rsi, [rsp+16]
    xor edx, edx
    xor r10d, r10d
    mov eax, 61
    syscall
    cmp rax, -4
    je .wait
    test rax, rax
    js .parent_error
.read_error_pipe:
    mov edi, [rsp]
    lea rsi, [rsp+24]
    mov edx, 8
    xor eax, eax
    syscall
    cmp rax, -4
    je .read_error_pipe
    test rax, rax
    js .parent_error
    cmp rax, 8
    je .exec_error
    test rax, rax
    jne .pipe_error
    # POSIX wait status: low 7 bits signal, upper byte normal exit code.
    mov eax, [rsp+16]
    mov edx, eax
    and edx, 127
    test edx, edx
    jz .normal
    lea eax, [rdx+256]
    jmp .parent_error
.normal:
    shr eax, 8
    and eax, 255
    jmp .parent_error
.exec_error:
    mov rax, [rsp+24]
    jmp .parent_error
.pipe_error:
    mov rax, -5
.parent_error:
    mov [rsp+32], rax
    mov edi, [rsp]
    mov eax, 3
    syscall
    mov rax, [rsp+32]
    jmp .done
.fork_failed:
    mov [rsp+32], rax
    mov edi, [rsp]
    mov eax, 3
    syscall
    mov edi, [rsp+4]
    mov eax, 3
    syscall
    mov rax, [rsp+32]
.done:
    add rsp, 64
    ret
.child:
    mov edi, [rsp]
    mov eax, 3
    syscall
    lea r8, [rip+bank]
    lea rdi, [r8+{PATH}]
    mov [rsp+40], rdi
    mov qword ptr [rsp+48], 0
    lea rsi, [rsp+40]
    mov rax, [r8]
    mov rdx, [rax]
    lea rdx, [rax+rdx*8+16]
    mov eax, 59
    syscall
    # execve only returns on error. Write the exact negative errno.
    mov [rsp+24], rax
.child_write:
    mov edi, [rsp+4]
    lea rsi, [rsp+24]
    mov edx, 8
    mov eax, 1
    syscall
    cmp rax, -4
    je .child_write
    mov edi, 127
    mov eax, 60
    syscall
    ud2
.invalid:
    mov rax, -22
    ret
'''

BLOCKS['process_windows'] = path_args() + f'''
    # Convert the explicit path into private UTF-16 scratch. No shell or
    # command line parsing: NULL command line uses the application name.
    sub rsp, 248
    mov r9d, ecx
    mov rdi, r8
    mov r8, rsi
    mov ecx, 65001
    mov edx, 8
    lea rax, [rdi+{PATH}]
    mov [rsp+32], rax
    mov qword ptr [rsp+40], 4095
    call qword ptr [rip+imp_mb_to_wide]
    mov eax, eax
    test eax, eax
    jz .last_error
    lea rsi, [rdi+{PATH}]
    mov word ptr [rsi+rax*2], 0

    # STARTUPINFOW (104 bytes) + PROCESS_INFORMATION (24 bytes).
    lea rdi, [rsp+96]
    xor eax, eax
    mov ecx, 16
    cld
    rep stosq
    mov dword ptr [rsp+96], 104
    mov rcx, rsi
    xor edx, edx
    xor r8d, r8d
    xor r9d, r9d
    mov qword ptr [rsp+32], 0
    mov qword ptr [rsp+40], 0
    mov qword ptr [rsp+48], 0
    mov qword ptr [rsp+56], 0
    lea rax, [rsp+96]
    mov [rsp+64], rax
    lea rax, [rsp+200]
    mov [rsp+72], rax
    call qword ptr [rip+imp_create_process]
    test eax, eax
    jz .last_error
    mov rcx, [rsp+200]
    mov edx, -1
    call qword ptr [rip+imp_wait_thread]
    test eax, eax
    jnz .wait_error
    mov rcx, [rsp+200]
    lea rdx, [rsp+224]
    call qword ptr [rip+imp_get_exit_code]
    test eax, eax
    jz .wait_error
    mov eax, [rsp+224]
    jmp .cleanup
.wait_error:
    call qword ptr [rip+imp_last_error]
    mov eax, eax
    test eax, eax
    jnz .negate_wait
    mov eax, 1
.negate_wait:
    neg rax
.cleanup:
    mov [rsp+232], rax
    mov rcx, [rsp+208]
    call qword ptr [rip+imp_close_handle]
    mov rcx, [rsp+200]
    call qword ptr [rip+imp_close_handle]
    mov rax, [rsp+232]
    jmp .done
.last_error:
    call qword ptr [rip+imp_last_error]
    mov eax, eax
    test eax, eax
    jnz .negate
    mov eax, 1
.negate:
    neg rax
.done:
    add rsp, 248
    ret
.invalid:
    mov rax, -22
    ret
'''

BLOCKS['fill'] = f'''
    mov r9, [r8]
    mov rcx, [r8-8]
    mov r10, [r8-16]
    {check("r9","rcx")}
    cmp r10, 255
    ja bad_byte
    lea r8, [rip+bank]
    lea rdi, [r8+r9+{BANK}]
    mov eax, r10d
    cld
    rep stosb
    xor eax, eax
    ret
'''


# Closed Winsock dynamic import table. Resolve only these fixed names from
# System32; user strings cannot select arbitrary DLLs or symbols.
WSA_NAMES = (
    'WSAStartup', 'WSACleanup', 'socket', 'ioctlsocket', 'connect',
    'WSAPoll', 'getsockopt', 'send', 'recv', 'closesocket', 'WSAGetLastError',
)
def wsa(name):
    return WSA + 8 + WSA_NAMES.index(name)*8

resolve = ''
literals = ''
for i,name in enumerate(WSA_NAMES):
    resolve += f'''
    mov rcx, rdi
    lea rdx, [rip+.name{i}]
    call qword ptr [rip+imp_get_proc]
    test rax, rax
    jz .failed
    mov [rsi+{wsa(name)}], rax
'''
    literals += f'.name{i}: .asciz "{name}"\n'
BLOCKS['wsa_init'] = f'''
    lea rsi, [rip+bank]
    cmp qword ptr [rsi+{WSA}], 1
    je .ready
    cmp qword ptr [rsi+{WSA}], -1
    je .unavailable
    sub rsp, 456
    lea rcx, [rip+.dll]
    xor edx, edx
    mov r8d, 0x800
    call qword ptr [rip+imp_load_library]
    test rax, rax
    jz .failed
    mov rdi, rax
    {resolve}
    mov ecx, 0x0202
    lea rdx, [rsp+32]
    call qword ptr [rsi+{wsa('WSAStartup')}]
    mov eax, eax
    test eax, eax
    jnz .startup_error
    cmp word ptr [rsp+32], 0x0202
    je .started
    call qword ptr [rsi+{wsa('WSACleanup')}]
.failed:
    mov eax, 10093
.startup_error:
    neg rax
    mov qword ptr [rsi+{WSA}], -1
    add rsp, 456
    ret
.started:
    mov qword ptr [rsi+{WSA}], 1
    add rsp, 456
.ready:
    xor eax, eax
    ret
.unavailable:
    mov rax, -10093
    ret
.dll: .asciz "ws2_32.dll"
{literals}
'''

def valid_endpoint(slot, invalid, busy):
    return f'''
    mov edx, 0xffffffff
    cmp rax, rdx
    ja .invalid
    test rcx, rcx
    jz .invalid
    cmp rcx, 65535
    ja .invalid
    lea rsi, [rip+bank]
    cmp qword ptr [rsi+{slot}], 0
    jne .busy
'''

def linux_connect(slot, datagram):
    return valid_endpoint(slot, -22, -16) + f'''
    # socket(AF_INET, SOCK_{'DGRAM' if datagram else 'STREAM'} | SOCK_NONBLOCK | SOCK_CLOEXEC, 0)
    sub rsp, 64
    mov [rsp], rax
    mov [rsp+8], rcx
    mov edi, 2
    mov esi, {2 if datagram else 1}+0x800+0x80000
    xor edx, edx
    mov eax, 41
    syscall
    test rax, rax
    js .ret
    mov [rsp+16], rax
    mov qword ptr [rsp+24], 0
    mov qword ptr [rsp+32], 0
    mov word ptr [rsp+24], 2
    mov ax, [rsp+8]
    rol ax, 8
    mov [rsp+26], ax
    mov eax, [rsp]
    bswap eax
    mov [rsp+28], eax
    mov edi, [rsp+16]
    lea rsi, [rsp+24]
    mov edx, 16
    mov eax, 42
    syscall
    test rax, rax
    jz .connected
    cmp rax, -115
    jne .close
    # Bounded nonblocking connect: poll for writability and read SO_ERROR.
    mov eax, [rsp+16]
    mov [rsp+40], eax
    mov dword ptr [rsp+44], 4
    lea rdi, [rsp+40]
    mov esi, 1
    mov edx, 5000
    mov eax, 7
    syscall
    test rax, rax
    js .close
    jz .timeout
    mov edi, [rsp+16]
    mov esi, 1
    mov edx, 4
    lea r10, [rsp+48]
    lea r8, [rsp+52]
    mov dword ptr [rsp+52], 4
    mov eax, 55
    syscall
    test rax, rax
    js .close
    mov eax, [rsp+48]
    test eax, eax
    jz .connected
    neg rax
    jmp .close
.timeout:
    mov rax, -110
.close:
    mov [rsp+56], rax
    mov edi, [rsp+16]
    mov eax, 3
    syscall
    mov rax, [rsp+56]
    jmp .ret
.connected:
    lea rsi, [rip+bank]
    mov rax, [rsp+16]
    inc rax
    mov [rsi+{slot}], rax
    xor eax, eax
.ret:
    add rsp, 64
    ret
.invalid:
    mov rax, -22
    ret
.busy:
    mov rax, -16
    ret
'''

def windows_connect(slot, datagram):
    return valid_endpoint(slot, -10022, -10037) + f'''
    sub rsp, 120
    mov [rsp+40], rax
    mov [rsp+48], rcx
    call helper_wsa_init
    test rax, rax
    js .ret
    lea rsi, [rip+bank]
    mov ecx, 2
    mov edx, {2 if datagram else 1}
    xor r8d, r8d
    call qword ptr [rsi+{wsa('socket')}]
    cmp rax, -1
    je .socket_error
    mov [rsp+56], rax
    mov rcx, rax
    mov edx, 0x8004667e
    lea r8, [rsp+80]
    mov dword ptr [rsp+80], 1
    call qword ptr [rsi+{wsa('ioctlsocket')}]
    test eax, eax
    jnz .last_error
    mov qword ptr [rsp+64], 0
    mov qword ptr [rsp+72], 0
    mov word ptr [rsp+64], 2
    mov ax, [rsp+48]
    rol ax, 8
    mov [rsp+66], ax
    mov eax, [rsp+40]
    bswap eax
    mov [rsp+68], eax
    mov rcx, [rsp+56]
    lea rdx, [rsp+64]
    mov r8d, 16
    call qword ptr [rsi+{wsa('connect')}]
    test eax, eax
    jz .connected
    call qword ptr [rsi+{wsa('WSAGetLastError')}]
    mov eax, eax
    cmp eax, 10035
    je .poll
    cmp eax, 10036
    jne .negative
.poll:
    mov rax, [rsp+56]
    mov [rsp+88], rax
    mov dword ptr [rsp+96], 0x0010
    lea rcx, [rsp+88]
    mov edx, 1
    mov r8d, 5000
    call qword ptr [rsi+{wsa('WSAPoll')}]
    test eax, eax
    js .last_error
    jz .timeout
    mov rcx, [rsp+56]
    mov edx, 0xffff
    mov r8d, 0x1007
    lea r9, [rsp+80]
    lea rax, [rsp+84]
    mov [rsp+32], rax
    mov dword ptr [rsp+84], 4
    call qword ptr [rsi+{wsa('getsockopt')}]
    test eax, eax
    jnz .last_error
    mov eax, [rsp+80]
    test eax, eax
    jz .connected
    jmp .negative
.timeout:
    mov eax, 10060
    jmp .negative
.last_error:
    call qword ptr [rsi+{wsa('WSAGetLastError')}]
    mov eax, eax
.negative:
    test eax, eax
    jnz .nonzero
    mov eax, 10022
.nonzero:
    neg rax
    mov [rsp+104], rax
    mov rcx, [rsp+56]
    call qword ptr [rsi+{wsa('closesocket')}]
    mov rax, [rsp+104]
    jmp .ret
.socket_error:
    call qword ptr [rsi+{wsa('WSAGetLastError')}]
    mov eax, eax
    test eax, eax
    jnz .neg_socket
    mov eax, 10022
.neg_socket:
    neg rax
    jmp .ret
.connected:
    mov rax, [rsp+56]
    inc rax
    mov [rsi+{slot}], rax
    xor eax, eax
.ret:
    add rsp, 120
    ret
.invalid:
    mov rax, -10022
    ret
.busy:
    mov rax, -10037
    ret
'''

def linux_transfer(slot, send, datagram):
    return f'''
    {check("rax","rcx")}
    lea r8, [rip+bank]
    mov r9, [r8+{slot}]
    test r9, r9
    jz .closed
    dec r9
    sub rsp, 40
    lea rax, [r8+rax+{BANK}]
    mov [rsp], rax
    mov [rsp+8], rcx
    mov [rsp+16], r9
    mov [rsp+24], r9d
    mov dword ptr [rsp+28], {4 if send else 1}
    lea rdi, [rsp+24]
    mov esi, 1
    mov edx, 5000
    mov eax, 7
    syscall
    test rax, rax
    js .ret
    jz .timeout
    mov edi, [rsp+16]
    mov rsi, [rsp]
    mov rdx, [rsp+8]
    mov r10d, {0x4000 if send else (32 if datagram else 0)}
    xor r8d, r8d
    xor r9d, r9d
    mov eax, {44 if send else 45}
    syscall
''' + ('''
    test rax, rax
    js .ret
    cmp rax, [rsp+8]
    jbe .ret
    mov rax, -90
''' if datagram and not send else '') + '''
    jmp .ret
.timeout:
    mov rax, -110
.ret:
    add rsp, 40
    ret
.closed:
    mov rax, -9
    ret
'''

def windows_transfer(slot, send):
    return f'''
    {check("rax","rcx")}
    lea rsi, [rip+bank]
    mov r9, [rsi+{slot}]
    test r9, r9
    jz .closed
    dec r9
    sub rsp, 88
    lea rax, [rsi+rax+{BANK}]
    mov [rsp+40], rax
    mov [rsp+48], rcx
    mov [rsp+56], r9
    mov [rsp+64], r9
    mov dword ptr [rsp+72], {0x10 if send else 0x100}
    lea rcx, [rsp+64]
    mov edx, 1
    mov r8d, 5000
    call qword ptr [rsi+{wsa('WSAPoll')}]
    test eax, eax
    js .error
    jz .timeout
    mov rcx, [rsp+56]
    mov rdx, [rsp+40]
    mov r8d, [rsp+48]
    xor r9d, r9d
    call qword ptr [rsi+{wsa('send' if send else 'recv')}]
    mov eax, eax
    test eax, eax
    js .error
    jmp .ret
.error:
    call qword ptr [rsi+{wsa('WSAGetLastError')}]
    mov eax, eax
    test eax, eax
    jnz .negative
    mov eax, 10022
.negative:
    neg rax
    jmp .ret
.timeout:
    mov rax, -10060
.ret:
    add rsp, 88
    ret
.closed:
    mov rax, -10038
    ret
'''

def linux_close(slot):
    return f'''
    lea r8, [rip+bank]
    mov rdi, [r8+{slot}]
    test rdi, rdi
    jz .closed
    mov qword ptr [r8+{slot}], 0
    dec rdi
    mov eax, 3
    syscall
    ret
.closed:
    mov rax, -9
    ret
'''

def windows_close(slot):
    return f'''
    lea rsi, [rip+bank]
    mov rcx, [rsi+{slot}]
    test rcx, rcx
    jz .closed
    mov qword ptr [rsi+{slot}], 0
    dec rcx
    sub rsp, 40
    call qword ptr [rsi+{wsa('closesocket')}]
    test eax, eax
    jz .ret
    call qword ptr [rsi+{wsa('WSAGetLastError')}]
    mov eax, eax
    test eax, eax
    jnz .negative
    mov eax, 10022
.negative:
    neg rax
.ret:
    add rsp, 40
    ret
.closed:
    mov rax, -10038
    ret
'''

for prefix, slot, datagram in (('tcp', TCP, False), ('udp', UDP, True)):
    BLOCKS[prefix+'_connect_linux'] = linux_connect(slot, datagram)
    BLOCKS[prefix+'_connect_windows'] = windows_connect(slot, datagram)
    for operation,send in (('send',True),('recv',False)):
        BLOCKS[prefix+'_'+operation+'_linux'] = linux_transfer(slot, send, datagram)
        BLOCKS[prefix+'_'+operation+'_windows'] = windows_transfer(slot, send)
    BLOCKS[prefix+'_close_linux'] = linux_close(slot)
    BLOCKS[prefix+'_close_windows'] = windows_close(slot)
