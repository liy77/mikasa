"""Assembly source for Windows arguments and the classic `fs` operations (developer only).

Private Astra ABI: RAX/RCX for one/two scalar parameters; R8 points to
descending contiguous argument slots for 3+ parameters. Preserve RBP, RBX,
R12-R15. Calls to Win64 APIs reserve a 32-byte home area and align RSP.

`fs_op(code, path, other)` returns a nonnegative value, or -1 on failure:
  0 kind of the entry (1 file, 2 directory, 3 other), following links
  1 byte length, following links
  2 kind without following a final link (links are 3)
  3 byte length without following a final link
  4 replace the file with `other`
  5 append `other` to the file
  6 create one directory
  7 remove a file
  8 remove an empty directory
  9 rename `path` to `other`, replacing a file
 10 copy the file `path` to `other`
"""
BLOCKS = {}

# ---------------------------------------------------------------- Windows argv
# The table has the layout of the Linux initial stack: argc, argv[0], argv...
# It lives in one VirtualAlloc block, so it never overlaps the byte bank.
WIDE_UNITS = 32768
WIDE = 0
TABLE = WIDE + WIDE_UNITS * 2 + 16
TABLE_BYTES = (WIDE_UNITS // 2 + 4) * 8
TEXT = TABLE + TABLE_BYTES
TEXT_BYTES = WIDE_UNITS * 3 + 16
TOTAL = TEXT + TEXT_BYTES

BLOCKS['args_windows'] = f'''
    sub rsp, 88
    call qword ptr [rip+imp_command_line]
    mov [rsp+64], rax
    xor ecx, ecx
    mov edx, {TOTAL}
    mov r8d, 0x3000
    mov r9d, 4
    call qword ptr [rip+imp_alloc]
    test rax, rax
    jz helper_fail
    mov rsi, rax
    mov r8, [rsp+64]
    lea rdi, [rsi+{WIDE}]
    xor r9d, r9d
    # The program name ends at the first blank outside quotes.
    xor ecx, ecx
.name:
    movzx eax, word ptr [r8]
    test eax, eax
    jz .named
    cmp eax, 34
    jne .name_plain
    xor ecx, 1
    add r8, 2
    jmp .name
.name_plain:
    test ecx, ecx
    jnz .name_keep
    cmp eax, 32
    je .named
    cmp eax, 9
    je .named
.name_keep:
    call .put
    add r8, 2
    jmp .name
.named:
    call .end
.next:
    movzx eax, word ptr [r8]
    test eax, eax
    jz .parsed
    cmp eax, 32
    je .blank
    cmp eax, 9
    jne .start
.blank:
    add r8, 2
    jmp .next
.start:
    xor ecx, ecx
.char:
    movzx eax, word ptr [r8]
    test eax, eax
    jz .finish
    cmp eax, 92
    je .slashes
    cmp eax, 34
    je .quote
    test ecx, ecx
    jnz .keep
    cmp eax, 32
    je .finish
    cmp eax, 9
    je .finish
.keep:
    call .put
    add r8, 2
    jmp .char
.quote:
    test ecx, ecx
    jz .toggle
    cmp word ptr [r8+2], 34
    jne .toggle
    call .put
    add r8, 4
    jmp .char
.toggle:
    xor ecx, 1
    add r8, 2
    jmp .char
.slashes:
    xor edx, edx
.count:
    cmp word ptr [r8], 92
    jne .counted
    inc edx
    add r8, 2
    jmp .count
.counted:
    cmp word ptr [r8], 34
    jne .emit
    mov r10d, edx
    shr edx, 1
    call .emit_all
    test r10d, 1
    jz .quote
    mov eax, 34
    call .put
    add r8, 2
    jmp .char
.emit:
    call .emit_all
    jmp .char
.finish:
    call .end
    jmp .next
.parsed:
    lea r8, [rsi+{WIDE}]
    mov r9, rdi
    sub r9, r8
    shr r9, 1
    lea rax, [rsi+{TEXT}]
    mov [rsp+32], rax
    mov qword ptr [rsp+40], {TEXT_BYTES}
    mov qword ptr [rsp+48], 0
    mov qword ptr [rsp+56], 0
    mov ecx, 65001
    xor edx, edx
    call qword ptr [rip+imp_wide_to_mb]
    mov eax, eax
    test eax, eax
    jz helper_fail
    lea rcx, [rsi+{TEXT}]
    lea rdx, [rcx+rax]
    lea r8, [rsi+{TABLE}]
    xor r9d, r9d
.entry:
    cmp rcx, rdx
    jae .stored
    mov [r8+r9*8+8], rcx
    inc r9
.scan:
    cmp byte ptr [rcx], 0
    lea rcx, [rcx+1]
    jne .scan
    jmp .entry
.stored:
    mov [r8], r9
    lea rax, [rip+bank]
    mov [rax], r8
    add rsp, 88
    ret
.emit_all:
    mov eax, 92
.again:
    test edx, edx
    jz .done
    call .put
    dec edx
    jmp .again
.end:
    xor eax, eax
.put:
    lea r11, [rsi+{WIDE + WIDE_UNITS * 2}]
    cmp rdi, r11
    jae helper_fail
    mov [rdi], ax
    add rdi, 2
.done:
    ret
'''

# RAX = user index. The table was built at entry.
BLOCKS['open_windows'] = '''
    lea r8, [rip+bank]
    mov rsi, [r8]
    mov rdx, [rsi]
    dec rdx
    cmp rax, rdx
    jae helper_bad
    mov r8, [rsi+rax*8+16]
    sub rsp, 88
    xor ecx, ecx
    mov edx, 65536
    mov [rsp+64], r8
    mov r8d, 0x3000
    mov r9d, 4
    call qword ptr [rip+imp_alloc]
    test rax, rax
    jz helper_fail
    mov rsi, rax
    mov [rsp+32], rax
    mov qword ptr [rsp+40], 32768
    mov r8, [rsp+64]
    mov r9, -1
    mov ecx, 65001
    mov edx, 8
    call qword ptr [rip+imp_mb_to_wide]
    test eax, eax
    jz helper_fail
    mov rcx, rsi
    mov edx, 0x80000000
    mov r8d, 7
    xor r9d, r9d
    mov qword ptr [rsp+32], 3
    mov qword ptr [rsp+40], 0x80
    mov qword ptr [rsp+48], 0
    call qword ptr [rip+imp_create_file]
    cmp rax, -1
    je helper_fail
    mov rdi, rax
    mov rcx, rsi
    xor edx, edx
    mov r8d, 0x8000
    call qword ptr [rip+imp_free]
    lea r8, [rip+bank]
    mov rcx, [r8+8]
    mov [r8+8], rdi
    test rcx, rcx
    jz .done
    call qword ptr [rip+imp_close_handle]
.done:
    add rsp, 88
    xor eax, eax
    ret
'''

# ---------------------------------------------------------------- classic fs
# Offsets inside the private filesystem state of files.rs.
PATH = 16
PATH_CAP = 32769
READ = PATH + PATH_CAP
LIST_COUNT = READ + 16 * 1024 * 1024 + 1
NAMES = LIST_COUNT + 8 + 4096 * 8
WIDE1 = NAMES + 1024 * 1024
FIND = WIDE1 + PATH_CAP * 2
SCRATCH = FIND + 592
WIDE2 = SCRATCH + 512

def copy(src, dst, tag):
    return f'''
    mov ecx, [{src}]
    test ecx, ecx
    jz .fail
    cmp ecx, {PATH_CAP - 1}
    ja .fail
    lea rsi, [{src}+4]
    lea rdi, [r11+{dst}]
    cld
.{tag}:
    lodsb
    test al, al
    jz .fail
    stosb
    dec ecx
    jnz .{tag}
    mov byte ptr [rdi], 0
'''

def dispatch(cases):
    return ''.join(f'    cmp rax, {n}\n    je {label}\n' for n, label in cases)

CASES = [(4, '.write'), (5, '.write'), (6, '.mkdir'), (7, '.unlink'), (8, '.rmdir'),
         (9, '.rename'), (10, '.copy')]

BLOCKS['fs_linux'] = f'''
    mov rax, [r8]
    mov r9, [r8-8]
    mov r10, [r8-16]
    lea r11, [rip+files]
    sub rsp, 40
    mov [rsp], rax
    mov [rsp+8], r10
    mov [rsp+16], r11
    {copy('r9', PATH, 'p1')}
    mov rax, [rsp]
    mov r10, [rsp+8]
    cmp rax, 3
    jbe .stat
    {dispatch(CASES)}
    jmp .fail
.stat:
    xor r10d, r10d
    cmp rax, 2
    jb .stat_go
    mov r10d, 0x100
.stat_go:
    mov rdi, -100
    lea rsi, [r11+{PATH}]
    lea rdx, [r11+{SCRATCH}]
    mov eax, 262
    syscall
    test rax, rax
    js .fail
    mov r11, [rsp+16]
    lea rdx, [r11+{SCRATCH}]
    test qword ptr [rsp], 1
    jz .kind
    mov rax, [rdx+48]
    jmp .out
.kind:
    mov eax, [rdx+24]
    and eax, 0xf000
    mov ecx, 1
    cmp eax, 0x8000
    je .known
    mov ecx, 2
    cmp eax, 0x4000
    je .known
    mov ecx, 3
.known:
    mov eax, ecx
    jmp .out
.write:
    mov edx, 0x80241
    cmp rax, 4
    je .open
    mov edx, 0x80441
.open:
    mov rdi, -100
    lea rsi, [r11+{PATH}]
    mov r10d, 0x1b6
    mov eax, 257
    syscall
    test rax, rax
    js .fail
    mov [rsp+24], rax
    mov rdi, rax
    mov r10, [rsp+8]
    mov edx, [r10]
    lea rsi, [r10+4]
.more:
    test rdx, rdx
    jz .written
    mov eax, 1
    syscall
    cmp rax, -4
    je .more
    test rax, rax
    jle .broken
    add rsi, rax
    sub rdx, rax
    jmp .more
.broken:
    mov eax, 3
    syscall
    jmp .fail
.written:
    mov eax, 3
    syscall
    jmp .status
.mkdir:
    mov rdi, -100
    lea rsi, [r11+{PATH}]
    mov edx, 0x1ff
    mov eax, 258
    syscall
    jmp .status
.unlink:
    xor edx, edx
    jmp .unlink_go
.rmdir:
    mov edx, 0x200
.unlink_go:
    mov rdi, -100
    lea rsi, [r11+{PATH}]
    mov eax, 263
    syscall
    jmp .status
.rename:
    {copy('r10', READ, 'p2')}
    mov rdi, -100
    lea rsi, [r11+{PATH}]
    mov rdx, -100
    lea r10, [r11+{READ}]
    mov eax, 264
    syscall
    jmp .status
.copy:
    {copy('r10', READ + 65536, 'p3')}
    mov rdi, -100
    lea rsi, [r11+{PATH}]
    mov edx, 0x80000
    xor r10d, r10d
    mov eax, 257
    syscall
    test rax, rax
    js .fail
    mov [rsp+24], rax
    mov rdi, rax
    mov r11, [rsp+16]
    lea rsi, [r11+{SCRATCH}]
    mov eax, 5
    syscall
    test rax, rax
    js .broken
    mov r11, [rsp+16]
    mov r10d, [r11+{SCRATCH}+24]
    mov eax, r10d
    and eax, 0xf000
    cmp eax, 0x8000
    jne .broken
    and r10d, 0x1ff
    mov rdi, -100
    lea rsi, [r11+{READ + 65536}]
    mov edx, 0x80241
    mov eax, 257
    syscall
    test rax, rax
    js .broken
    mov [rsp+32], rax
.chunk:
    mov rdi, [rsp+24]
    mov r11, [rsp+16]
    lea rsi, [r11+{READ}]
    mov edx, 65536
    xor eax, eax
    syscall
    cmp rax, -4
    je .chunk
    test rax, rax
    js .copy_fail
    jz .copied
    mov rdx, rax
    mov rdi, [rsp+32]
.copy_more:
    mov eax, 1
    syscall
    cmp rax, -4
    je .copy_more
    test rax, rax
    jle .copy_fail
    add rsi, rax
    sub rdx, rax
    jnz .copy_more
    jmp .chunk
.copy_fail:
    mov rdi, [rsp+32]
    mov eax, 3
    syscall
    mov rdi, [rsp+24]
    jmp .broken
.copied:
    mov rdi, [rsp+24]
    mov eax, 3
    syscall
    mov rdi, [rsp+32]
    mov eax, 3
    syscall
.status:
    test rax, rax
    js .fail
    xor eax, eax
    jmp .out
.fail:
    mov rax, -1
.out:
    add rsp, 40
    ret
'''

def wide(src, dst):
    return f'''
    mov ecx, 65001
    mov edx, 8
    lea r8, [rsi+{src}]
    mov r9, -1
    lea rax, [rsi+{dst}]
    mov [rsp+32], rax
    mov qword ptr [rsp+40], {PATH_CAP}
    call qword ptr [rip+imp_mb_to_wide]
    test eax, eax
    jz .fail
'''

def open_file(access, disposition, share=7):
    return f'''
    lea rcx, [rsi+{WIDE1}]
    mov edx, {access}
    mov r8d, {share}
    xor r9d, r9d
    mov qword ptr [rsp+32], {disposition}
    mov qword ptr [rsp+40], 0x80
    mov qword ptr [rsp+48], 0
    call qword ptr [rip+imp_create_file]
    cmp rax, -1
    je .fail
    mov rdi, rax
'''

BLOCKS['fs_windows'] = f'''
    mov rax, [r8]
    mov r9, [r8-8]
    mov r10, [r8-16]
    lea r11, [rip+files]
    sub rsp, 88
    mov [rsp+64], rax
    mov [rsp+72], r10
    {copy('r9', PATH, 'p1')}
    mov rsi, r11
    {wide(PATH, WIDE1)}
    mov rax, [rsp+64]
    cmp rax, 3
    jbe .stat
    {dispatch(CASES)}
    jmp .fail
.stat:
    lea rcx, [rsi+{WIDE1}]
    xor edx, edx
    lea r8, [rsi+{SCRATCH}]
    call qword ptr [rip+imp_attributes]
    test eax, eax
    jz .fail
    mov ecx, [rsi+{SCRATCH}]
    test ecx, 0x400
    jz .info
    cmp qword ptr [rsp+64], 2
    jae .info
    # Follow a link through an open handle.
    lea rcx, [rsi+{WIDE1}]
    mov edx, 0x80
    mov r8d, 7
    xor r9d, r9d
    mov qword ptr [rsp+32], 3
    mov qword ptr [rsp+40], 0x2000000
    mov qword ptr [rsp+48], 0
    call qword ptr [rip+imp_create_file]
    cmp rax, -1
    je .fail
    mov rdi, rax
    mov rcx, rax
    lea rdx, [rsi+{SCRATCH}]
    call qword ptr [rip+imp_handle_info]
    mov [rsp+80], eax
    mov rcx, rdi
    call qword ptr [rip+imp_close_handle]
    cmp dword ptr [rsp+80], 0
    je .fail
    # BY_HANDLE_FILE_INFORMATION keeps the size four bytes later.
    mov eax, [rsi+{SCRATCH}+32]
    mov [rsi+{SCRATCH}+28], eax
    mov eax, [rsi+{SCRATCH}+36]
    mov [rsi+{SCRATCH}+32], eax
    and dword ptr [rsi+{SCRATCH}], 0xfffffbff
.info:
    test qword ptr [rsp+64], 1
    jz .kind
    mov eax, [rsi+{SCRATCH}+28]
    shl rax, 32
    mov ecx, [rsi+{SCRATCH}+32]
    or rax, rcx
    jmp .out
.kind:
    mov ecx, [rsi+{SCRATCH}]
    mov eax, 3
    test ecx, 0x400
    jnz .out
    mov eax, 2
    test ecx, 0x10
    jnz .out
    mov eax, 1
    jmp .out
.write:
    cmp rax, 5
    je .append
    {open_file('0x40000000', 2)}
    jmp .opened
.append:
    {open_file('4', 4)}
.opened:
    mov r10, [rsp+72]
    mov r8d, [r10]
    test r8d, r8d
    jz .written
    lea rdx, [r10+4]
    mov rcx, rdi
    lea r9, [rsp+80]
    mov dword ptr [rsp+80], 0
    mov qword ptr [rsp+32], 0
    call qword ptr [rip+imp_write_file]
    test eax, eax
    jz .broken
    mov r10, [rsp+72]
    mov eax, [rsp+80]
    cmp eax, [r10]
    jne .broken
.written:
    mov rcx, rdi
    call qword ptr [rip+imp_close_handle]
    jmp .status
.broken:
    mov rcx, rdi
    call qword ptr [rip+imp_close_handle]
    jmp .fail
.mkdir:
    lea rcx, [rsi+{WIDE1}]
    xor edx, edx
    call qword ptr [rip+imp_create_dir]
    jmp .status
.unlink:
    lea rcx, [rsi+{WIDE1}]
    call qword ptr [rip+imp_delete_file]
    jmp .status
.rmdir:
    lea rcx, [rsi+{WIDE1}]
    call qword ptr [rip+imp_remove_dir]
    jmp .status
.rename:
    call .second
    lea rcx, [rsi+{WIDE1}]
    lea rdx, [rsi+{WIDE2}]
    mov r8d, 1
    call qword ptr [rip+imp_move_file]
    jmp .status
.copy:
    call .second
    lea rcx, [rsi+{WIDE1}]
    lea rdx, [rsi+{WIDE2}]
    xor r8d, r8d
    call qword ptr [rip+imp_copy_file]
.status:
    test eax, eax
    jz .fail
    xor eax, eax
    jmp .out
.second:
    # Called from the frame: 8 more bytes on the stack.
    mov r10, [rsp+80]
    mov r11, rsi
    {copy('r10', PATH, 'p2').replace('.fail', '.second_fail')}
    mov rsi, r11
    sub rsp, 56
    {wide(PATH, WIDE2).replace('.fail', '.wide_fail')}
    add rsp, 56
    ret
.wide_fail:
    add rsp, 56
.second_fail:
    add rsp, 8
.fail:
    mov rax, -1
.out:
    add rsp, 88
    ret
'''
