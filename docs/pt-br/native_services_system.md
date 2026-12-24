# Biblioteca @system: tempo e sistema

[English](../en/native_services_system.md) · [Referência do repositório](../native_services_system.md)

A biblioteca `@system` fornece horário civil, relógio monotônico, espera, informações do processo e caminhos reais do hospedeiro. Funciona no interpretador, VM com verificação de ownership, JIT Cranelift e AOT hospedado Windows PE/Linux ELF. Não modifica o mecanismo de tempo do AOT independente. Veja o [guia de serviços](native-services.md). O JIT exige a feature jit. Argumentos e retornos são int (i64); os textos são gravados no banco binário verificado de 1 MiB.

```sh
astra run main.mika
astra run --owned main.mika
astra jit main.mika
astra native-services main.mika
```

## API completa (operações 700–712)

| Operação | Assinatura (retorna `int`) | Sucesso |
|---|---|---|
| 700 | `wall_ns()` | Nanossegundos desde a época Unix |
| 701 | `wall_ms()` | Milissegundos desde a época Unix |
| 702 | `monotonic_ns()` | Nanossegundos monotônicos decorridos |
| 703 | `monotonic_ms()` | Milissegundos monotônicos decorridos |
| 704 | `system_sleep_ns(nanos: int)` | 0 |
| 705 | `system_sleep_ms(millis: int)` | 0 |
| 706 | `process_id()` | ID do processo hospedeiro |
| 707 | `available_parallelism()` | Estimativa do SO de paralelismo lógico disponível |
| 708 | `current_dir(offset: int, capacity: int)` | Quantidade de bytes |
| 709 | `temp_dir(offset: int, capacity: int)` | Quantidade de bytes |
| 710 | `current_exe(offset: int, capacity: int)` | Quantidade de bytes |
| 711 | `platform(offset: int, capacity: int)` | Quantidade de bytes |
| 712 | `architecture(offset: int, capacity: int)` | Quantidade de bytes |

## Relógios e espera

O horário civil usa o SystemTime real do hospedeiro, não um relógio simulado;
pode retroceder quando o relógio é ajustado. Valores anteriores à época Unix e
valores positivos fora da faixa i64 retornam -9. Milissegundos truncam frações
inferiores a um milissegundo. O tempo monotônico usa Instant do hospedeiro, com
origem pertencente ao estado de serviço de uma execução lógica, e não é uma
data Unix. Não compare origens de execuções distintas. Nanossegundos são uma
unidade, não uma promessa de resolução física do relógio.

A espera bloqueia a thread que a invoca com a primitiva de espera do
hospedeiro; o escalonamento pode prolongar a espera. A faixa aceita é de 0 a
60.000 ms ou 60.000.000.000 ns, inclusive. Durações negativas ou excessivas
são rejeitadas antes da espera. Chamadas repetidas podem esperar por um total
maior. Essas operações têm efeitos e não podem ser usadas em funções Pure.

### Exemplo: tempo decorrido e informações reais do hospedeiro com System

Use diretamente os métodos estáticos de `System`; valores escalares não precisam de acesso ao banco.

```mika
import { System } from @system

func main() {
    start = System::monotonicMillis()
    System::sleepMillis(10)
    println(System::monotonicMillis() >= start)
    println(System::wallMillis() > 0)
    println(System::processId() > 0 && System::availableParallelism() > 0)
}
```

Arquivo executável: [system_elapsed_example.mika](../../examples/native/system_elapsed_example.mika). Três verificações imprimem `true`.

## Processo hospedeiro, plataforma e caminhos

`process_id` e `current_exe` informam o processo hospedeiro real, não
necessariamente o arquivo-fonte ou artefato de VM. No AOT hospedado com --wsl,
o broker continua no hospedeiro Windows. `available_parallelism` informa a
melhor estimativa do runtime do paralelismo lógico disponível, não a quantidade
instantânea de CPUs ociosas. `platform` e `architecture` retornam textos do
hospedeiro (por exemplo, windows, linux, x86_64, aarch64).

Caminhos e textos da plataforma usam deslocamento e capacidade verificados em
bytes, UTF-8 estrito, sem NUL final; o retorno é a quantidade de bytes escritos.
Capacidade insuficiente não modifica o banco. Caminhos não representáveis
retornam -10, sem substituição de caracteres. Os diretórios atual e temporário
são consultados conforme necessário, não criados. O diretório temporário
segue o ambiente real do hospedeiro, não as alterações do ambiente lógico
separado de `@io`. O serviço não modifica globalmente processo, ambiente
ou diretório de trabalho.

### Exemplo: imprimir caminhos e plataforma com System

A classe devolve caminhos/plataforma como strings; não é necessário escrever offsets manualmente.

```mika
import { System } from @system

func main() {
    println(System::currentDirectory())
    println(System::tempDirectory())
    println(System::executablePath())
    println(System::platform())
    println(System::architecture())
}
```

Arquivo executável: [system_paths_example.mika](../../examples/native/system_paths_example.mika). Imprime os caminhos e a plataforma reais do host.

## Erros e verificação

| Código | Significado |
|---|---|
| -1 | Argumentos inválidos, argumentos reservados, duração ou faixa do banco |
| -5 | Falha do SO hospedeiro |
| -6 | Capacidade de saída insuficiente |
| -9 | Estouro numérico ou instante anterior à época Unix |
| -10 | Caminho que não é UTF-8 |

Operações não atribuídas causam erro de execução em vez de sucesso silencioso.
Os testes do serviço usam relógios reais, espera da thread, caminhos, IDs de
processo e paralelismo disponível, incluindo casos de limites e UTF-8 inválido.
O exemplo de composição testa a paridade do gateway. O serviço não é uma
sandbox e não está disponível em execução protegida ou em funções Pure.

## Helpers procedurais com Buffer (compatibilidade)

As consultas de alto nível de @system retornam strings diretamente.

- `system_current_directory() -> str`
- `system_temp_directory() -> str`
- `system_executable_path() -> str`
- `system_platform() -> str`
- `system_architecture() -> str`
- `system_os_name() -> str`
- `system_os_version() -> str`
- `system_kernel_version() -> str`
- `system_hostname() -> str`
- `system_cpu_brand() -> str`
- `system_snapshot_json() -> str`
- `system_disks_json() -> str`
- `system_networks_json() -> str`
- `system_cpus_json() -> str`

- `system_sleep_ns(nanos: int) -> int`
- `system_sleep_ms(millis: int) -> int`
- `system_os_name_into(offset: int, capacity: int) -> int`
- `system_os_version_into(offset: int, capacity: int) -> int`
- `system_kernel_version_into(offset: int, capacity: int) -> int`
- `system_hostname_into(offset: int, capacity: int) -> int`
- `system_cpu_brand_into(offset: int, capacity: int) -> int`
- `system_snapshot_json_into(offset: int, capacity: int) -> int`
- `system_disks_json_into(offset: int, capacity: int) -> int`
- `system_networks_json_into(offset: int, capacity: int) -> int`
- `system_cpus_json_into(offset: int, capacity: int) -> int`
- `system_memory_total() -> int`
- `system_memory_available() -> int`
- `system_memory_used() -> int`
- `system_memory_free() -> int`
- `system_swap_total() -> int`
- `system_swap_used() -> int`
- `system_uptime_seconds() -> int`
- `system_boot_time() -> int`
- `system_physical_cores() -> int`
- `system_logical_cores() -> int`
- `system_cpu_usage_basis_points() -> int`
- `system_refresh() -> int`
- `system_process_resident_memory() -> int`
- `system_process_virtual_memory() -> int`

Memória e swap em bytes, uptime/boot em segundos e CPU em centésimos percentuais (10000 = 100%). CPU retorna -12 até a segunda amostra válida; -11 significa indisponível. Os resultados vêm do host do broker, não do convidado. O provedor sysinfo oferece implementações Windows, Linux, Android, macOS e iOS, com métricas dependentes do sandbox. Os testes reais do Mikasa são Windows/Linux; o emissor AOT continua PE/ELF x86-64 (não executáveis macOS/mobile).

```mika
import { system_platform, system_memory_total, system_snapshot_json } from @system
func main() {
    println(system_platform())
    println(system_memory_total())
    println(system_snapshot_json())
}
```

## Classe estática System

Importe System de @system. É uma classe utilitária estática baseada no mesmo serviço nativo do host, não uma instância, dados de hardware simulados ou estado global mutável de processo.

| Métodos estáticos | Resultado |
| --- | --- |
| System::wallNanos(), System::wallMillis() | Timestamp Unix do host |
| System::monotonicNanos(), System::monotonicMillis() | Relógio monotônico da execução |
| System::sleepNanos(nanos), System::sleepMillis(millis) | 0 ou erro negativo; bloqueia a thread chamadora |
| System::processId(), System::availableParallelism() | PID real do host e estimativa de paralelismo pelo SO |
| System::currentDirectory(), System::tempDirectory(), System::executablePath() | Caminhos do host em texto UTF-8 |
| System::platform(), System::architecture() | Strings de sistema operacional e arquitetura |
| System::osName(), System::osVersion(), System::kernelVersion(), System::hostname(), System::cpuBrand() | Strings de informações do SO e da CPU |
| System::memoryTotal(), System::memoryAvailable(), System::memoryUsed(), System::memoryFree(), System::swapTotal(), System::swapUsed() | Quantidades de memória em bytes |
| System::uptimeSeconds(), System::bootTime() | Segundos de uptime e segundos Unix de inicialização |
| System::physicalCores(), System::logicalCores() | Quantidade de núcleos físicos/lógicos |
| System::cpuUsageBasisPoints(), System::refresh() | Uso de CPU em pontos-base e status de atualização da amostra |
| System::residentMemory(), System::virtualMemory() | Memória residente/virtual do processo do host em bytes |
| System::snapshotInto(output), System::disksInto(output), System::networksInto(output), System::cpusInto(output) | Bytes JSON escritos em Buffer ou código negativo |

Métodos numéricos preservam os erros, limites do relógio e semântica de amostragem do serviço bruto. Em AOT com broker, os dados são do host do broker. Os métodos de texto utilizam o auxiliar existente com limite de 32 KiB. Os métodos JSON recebem um Buffer explícito: a capacidade é verificada, resultados negativos preservam a saída e o retorno em bytes não inclui terminador. O tamanho do Buffer permanece igual para reaproveitamento.

```mika
import { System } from @system
import { Buffer } from @buffer

func main() {
    println(System::platform())
    println(System::architecture())
    start = System::monotonicNanos()
    println(System::sleepMillis(10) == 0)
    println(System::monotonicNanos() >= start)
    snapshot = Buffer::alloc(32768)
    n = System::snapshotInto(snapshot)
    if n > 0 {
        exact = snapshot.slice(0,n)
        println(exact.toString())
        exact.free()
    }
    snapshot.free()
}
```
