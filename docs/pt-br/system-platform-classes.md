# @system — classes de plataforma gerenciadas

[English](../en/system-platform-classes.md) · [API de sistema de baixo nível](native_services_system.md).

Consultas nativas, somente leitura, em classes estáticas Mikasa. O broker
consulta o host real da execução. Não expõe ponteiros do sistema, handles
de kernel ou chamadas arbitrárias. AOT com serviços produz código PE/ELF
real nos hosts Windows/Linux suportados e encaminha essas consultas;
o AOT independente não oferece estas classes. VM, VM owned e JIT opcional
usam o mesmo dispatcher. Rust gerado utiliza separadamente as APIs Rust/FFI.
A presença dos métodos de macOS/iOS/Android não prova que o SDK inteiro
funciona nesses sistemas.

```mika
import { System, Win32, Linux } from @system
func main() {
    println(System::page_size())
    if System::is_linux() {
        println(Linux::effective_uid())
    }
    if Win32::supported() {
        println(Win32::allocation_granularity())
    }
}
```

## Identidade compartilhada System

| Método estático | Significado |
| --- | --- |
| `abi_id()` | 1 Windows, 2 macOS, 3 iOS, 4 Android, 5 Linux, 0 desconhecido |
| `pointer_bits()` | Largura de ponteiro do host |
| `page_size()` | Tamanho de página em bytes |
| `thread_id()` | Identificador da thread chamadora do host, não task do guest |
| `is_windows()`, `is_macos()`, `is_ios()`, `is_android()`, `is_linux()` | Identificação exata da ABI |

Cada classe oferece `supported()`, a verificação exata de sua ABI.
A importação da classe não significa suporte no sistema que executa.

## Win32

`allocation_granularity()` bytes; `processor_architecture()` número de
arquitetura Windows; `tick_count_millis()` milissegundos decorridos do sistema;
`qpc_ticks()` contador de desempenho; `qpc_frequency()` ticks por segundo;
`total_physical_memory()` e `available_physical_memory()` em bytes.

## Linux

`uid()`, `gid()`, `effective_uid()`, `effective_gid()` são identidades
numéricas do processo; `boot_time_nanos()` consulta nanossegundos decorridos
do relógio de boot, não timestamp Unix; `load1m_milli()`, `load5m_milli()`,
`load15m_milli()` representam médias de carga multiplicadas por 1000,
não porcentagem de CPU.

## MacOS e IOS

Cada classe oferece `machine()`, `machine_into(output: Buffer)`,
`physical_memory()`, `logical_cpu_count()`, `physical_cpu_count()`,
`uptime_raw_nanos()`. Machine é o identificador de arquitetura retornado por
uname, não nome comercial Apple. Os quatro últimos consultam operações
Apple compartilhadas, mas a classe exige sua plataforma exata:
`MacOS` em macOS e `IOS` em iOS.

## Android

`sdk_int()` é o nível de SDK Android; `boot_time_nanos()` consulta
nanossegundos decorridos do relógio de boot; `uid()` o UID do processo;
`release()` e `abi()` exibem versão do SO e ABI primária.
`release_into(output: Buffer)` e `abi_into(output: Buffer)` retornam
status explícito em vez de texto vazio no erro.

## Erros e texto

Consultas escalares e Into preservam o status nativo: valores negativos
indicam erro, incluindo `-11` plataforma errada, `-5` erro do SO,
`-6` capacidade insuficiente, `-9` limite, `-10` codificação e
`-1` argumento inválido. Into não negativo indica quantidade de bytes
escritos; trunque o buffer nessa quantidade antes de ler. Conveniências
textuais retornam vazio em erro/ausência. Use Into para verificar a causa.
As conveniências antigas de System também passam a retornar vazio em
erro, sem tentar truncar Buffer com tamanho negativo.

[Exemplo verificável](../../examples/native/system_platform_classes.mika)
testa a identidade, consultas reais na plataforma correspondente e
status explícitos na plataforma incompatível.
