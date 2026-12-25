# @system — classes de plataforma gerenciadas

[English](../en/system-platform-classes.md) · [API de sistema de baixo nível](native_services_system.md).

Consultas nativas, somente leitura, em classes estáticas Mikasa. O broker
consulta o host real da execução. Não expõe ponteiros do sistema, handles
de kernel ou chamadas arbitrárias. AOT com serviços produz código PE/ELF
real nos hosts Windows/Linux suportados e encaminha essas consultas;
o AOT independente não oferece estas classes. VM, VM owned e JIT opcional
usam o mesmo dispatcher. Precise utiliza separadamente as APIs Rust/FFI.
A presença dos métodos de macOS/iOS/Android não prova que o SDK inteiro
funciona nesses sistemas.

```mika
import { System, Win32, Linux } from @system
func main() {
    println(System::pageSize())
    if System::isLinux() {
        println(Linux::effectiveUid())
    }
    if Win32::supported() {
        println(Win32::allocationGranularity())
    }
}
```

## Identidade compartilhada System

| Método estático | Significado |
| --- | --- |
| `abiId()` | 1 Windows, 2 macOS, 3 iOS, 4 Android, 5 Linux, 0 desconhecido |
| `pointerBits()` | Largura de ponteiro do host |
| `pageSize()` | Tamanho de página em bytes |
| `threadId()` | Identificador da thread chamadora do host, não task do guest |
| `isWindows()`, `isMacOS()`, `isIOS()`, `isAndroid()`, `isLinux()` | Identificação exata da ABI |

Cada classe oferece `supported()`, a verificação exata de sua ABI.
A importação da classe não significa suporte no sistema que executa.

## Win32

`allocationGranularity()` bytes; `processorArchitecture()` número de
arquitetura Windows; `tickCountMillis()` milissegundos decorridos do sistema;
`qpcTicks()` contador de desempenho; `qpcFrequency()` ticks por segundo;
`totalPhysicalMemory()` e `availablePhysicalMemory()` em bytes.

## Linux

`uid()`, `gid()`, `effectiveUid()`, `effectiveGid()` são identidades
numéricas do processo; `bootTimeNanos()` consulta nanossegundos decorridos
do relógio de boot, não timestamp Unix; `load1mMilli()`, `load5mMilli()`,
`load15mMilli()` representam médias de carga multiplicadas por 1000,
não porcentagem de CPU.

## MacOS e IOS

Cada classe oferece `machine()`, `machineInto(output: Buffer)`,
`physicalMemory()`, `logicalCpuCount()`, `physicalCpuCount()`,
`uptimeRawNanos()`. Machine é o identificador de arquitetura retornado por
uname, não nome comercial Apple. Os quatro últimos consultam operações
Apple compartilhadas, mas a classe exige sua plataforma exata:
`MacOS` em macOS e `IOS` em iOS.

## Android

`sdkInt()` é o nível de SDK Android; `bootTimeNanos()` consulta
nanossegundos decorridos do relógio de boot; `uid()` o UID do processo;
`release()` e `abi()` exibem versão do SO e ABI primária.
`releaseInto(output: Buffer)` e `abiInto(output: Buffer)` retornam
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
