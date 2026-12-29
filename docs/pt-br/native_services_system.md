# Biblioteca @system: tempo e sistema

[English](../en/native_services_system.md) · [Referência do repositório](../native_services_system.md)

O módulo `@system` oferece relógios, informações do processo, caminhos e solicitações de acesso. Para acessar o sistema pelo Native, habilite os serviços do host em um programa de confiança. O Rust gerado usa Cargo e o JIT requer uma instalação com JIT.

```sh
mikasa run --services main.mika
astra run main.mika
mikasa jit main.mika
astra jit main.mika
mikasa run --backend rust main.mika
```

## Permissões do sistema

Consulte o estado ao iniciar. Chame `System::request_permission(permission)` só depois de explicar a necessidade e receber uma ação do usuário. O exemplo apenas consulta a câmera.

```mikasa
import { System } from @system

func main() {
    permission = System::permission_camera()
    status = System::permission_status(permission)
    println(status)
}
```

As funções equivalentes de baixo nível são `system_permission_status(permission_id: int)` (1435) e `system_request_permission(permission_id: int)` (1436). Use os identificadores da classe `System`.

| Identificador em System | Windows | macOS |
| --- | --- | --- |
| `permission_admin()` | Consulta o token ou pede outra instância via UAC | Consulta se o processo é root |
| `permission_firewall()` | Abre a proteção de rede | Abre os ajustes de firewall |
| `permission_camera()`, `permission_microphone()`, `permission_location()` | Abre os ajustes de privacidade | Abre os ajustes de privacidade |
| `permission_notifications()`, `permission_full_disk()` | Abre notificações ou acesso ao sistema de arquivos | Abre notificações ou acesso total ao disco |
| `permission_screen_capture()`, `permission_accessibility()`, `permission_input_monitoring()` | Indisponível | Consulta e pede acesso pelas APIs do macOS |

O retorno `1` confirma o acesso e `0` indica ausência de acesso ou recusa. `2` indica abertura solicitada aos ajustes ou ao UAC e `3` indica pedido ao macOS sem confirmação. Consulte de novo após a ação do usuário ou reinicie o aplicativo se necessário. `-11` indica consulta ou operação indisponível, inclusive quando só há um painel de ajustes. `-1` significa identificador inválido e `-5` indica erro do sistema. Em outros Unix há só consulta de root.

O Windows inicia outra instância do hospedeiro com os mesmos argumentos. O processo original mantém o token anterior. Evite repetir efeitos durante a inicialização e execute apenas programas confiáveis. O firewall permanece sob controle do usuário. No macOS, o acesso se aplica ao aplicativo hospedeiro. O painel pode variar entre versões e apps empacotados ainda precisam declarar o uso dos recursos.

## API básica (operações 700–712)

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
    start = System::monotonic_millis()
    System::sleep_millis(10)
    println(System::monotonic_millis() >= start)
    println(System::wall_millis() > 0)
    println(System::process_id() > 0 && System::available_parallelism() > 0)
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
    println(System::current_directory())
    println(System::temp_directory())
    println(System::executable_path())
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
| System::wall_nanos(), System::wall_millis() | Timestamp Unix do host |
| System::monotonic_nanos(), System::monotonic_millis() | Relógio monotônico da execução |
| System::sleep_nanos(nanos), System::sleep_millis(millis) | 0 ou erro negativo; bloqueia a thread chamadora |
| System::process_id(), System::available_parallelism() | PID real do host e estimativa de paralelismo pelo SO |
| System::current_directory(), System::temp_directory(), System::executable_path() | Caminhos do host em texto UTF-8 |
| System::platform(), System::architecture() | Strings de sistema operacional e arquitetura |
| System::os_name(), System::os_version(), System::kernel_version(), System::hostname(), System::cpu_brand() | Strings de informações do SO e da CPU |
| System::memory_total(), System::memory_available(), System::memory_used(), System::memory_free(), System::swap_total(), System::swap_used() | Quantidades de memória em bytes |
| System::uptime_seconds(), System::boot_time() | Segundos de uptime e segundos Unix de inicialização |
| System::physical_cores(), System::logical_cores() | Quantidade de núcleos físicos/lógicos |
| System::cpu_usage_basis_points(), System::refresh() | Uso de CPU em pontos-base e status de atualização da amostra |
| System::resident_memory(), System::virtual_memory() | Memória residente/virtual do processo do host em bytes |
| System::snapshot_into(output), System::disks_into(output), System::networks_into(output), System::cpus_into(output) | Bytes JSON escritos em Buffer ou código negativo |

Métodos numéricos preservam os erros, limites do relógio e semântica de amostragem do serviço bruto. Em AOT com broker, os dados são do host do broker. Os métodos de texto utilizam o auxiliar existente com limite de 32 KiB. Os métodos JSON recebem um Buffer explícito: a capacidade é verificada, resultados negativos preservam a saída e o retorno em bytes não inclui terminador. O tamanho do Buffer permanece igual para reaproveitamento.

```mika
import { System } from @system
import { Buffer } from @buffer

func main() {
    println(System::platform())
    println(System::architecture())
    start = System::monotonic_nanos()
    println(System::sleep_millis(10) == 0)
    println(System::monotonic_nanos() >= start)
    snapshot = Buffer::alloc(32768)
    n = System::snapshot_into(snapshot)
    if n > 0 {
        exact = snapshot.slice(0,n)
        println(exact.to_string())
        exact.free()
    }
    snapshot.free()
}
```

## ABI nativa do host (opcodes 1400–1411)

Estas funções somente de leitura usam adaptadores tipados do sistema
operacional, sem ponteiros enviados pelo programa ou syscalls arbitrárias.
Em outro host, operações específicas retornam `-11`. O serviço roda no
**processo anfitrião real**; um PE/ELF de outro alvo ou um guest WSL não
muda o sistema ou a largura dos ponteiros do anfitrião. Consulte
`system_abi_id()` antes de selecionar as funções específicas.

| Opcode | Função | Host | Resultado |
|---|---|---|---|
| 1400 | `system_abi_id()` | todos | 1 Windows, 2 macOS, 3 iOS, 4 Android, 5 Linux, 0 outro |
| 1401 | `system_pointer_bits()` | todos | Largura do ponteiro do host em bits |
| 1402 | `system_page_size()` | cinco acima | GetNativeSystemInfo Win32 ou sysconf POSIX, em bytes |
| 1403 | `system_thread_id()` | cinco acima | Identificador da thread real do anfitrião, não da tarefa guest |
| 1404 | `win32_allocation_granularity()` | Windows | Granularidade de alocação em bytes |
| 1405 | `win32_processor_architecture()` | Windows | Código SYSTEM_INFO da arquitetura; por exemplo 0 x86, 9 AMD64, 12 ARM64 |
| 1406 | `win32_tick_count_ms()` | Windows | Milissegundos de atividade GetTickCount64, não hora de calendário |
| 1407 | `macos_machine_into(offset, capacity)` | macOS | Bytes UTF-8 do campo machine de uname; retorna quantidade |
| 1408 | `ios_machine_into(offset, capacity)` | iOS | Bytes UTF-8 do campo machine de uname; retorna quantidade |
| 1409 | `android_sdk_int()` | Android | Inteiro SDK da propriedade de build somente de leitura |
| 1410 | `linux_uid()` | Linux | UID real do processo anfitrião |
| 1411 | `linux_gid()` | Linux | GID real do processo anfitrião |

`-1` argumentos/faixa inválidos, `-5` erro do SO, `-6` capacidade
insuficiente, `-9` overflow, `-10` codificação inválida, `-11` host
incompatível. Erros não escrevem resultados parciais. Strings machine
não incluem NUL final. É uma primeira superfície de ABI limitada,
não acesso irrestrito ao Win32, Darwin, iOS, Android NDK ou Linux.
Os adaptadores móveis são condicionados ao alvo de compilação; isto não
comprova build Astra móvel completo, backend AOT independente nem
distribuição móvel. AOT independente não implementa estes serviços.

Veja [o exemplo de ABI com a mesma fonte](../../examples/native/system_abi.mika).

### Hardware, relógios e informações nativas avançadas (1412–1429)

| Opcode | Função | Host | Valor |
|---|---|---|---|
| 1412 | `win32_qpc_ticks()` | Windows | Ticks brutos de QueryPerformanceCounter |
| 1413 | `win32_qpc_frequency()` | Windows | Ticks por segundo de QueryPerformanceFrequency |
| 1414 | `win32_total_physical_memory()` | Windows | Memória física total em bytes via GlobalMemoryStatusEx |
| 1415 | `win32_available_physical_memory()` | Windows | Memória física disponível em bytes via GlobalMemoryStatusEx |
| 1416 | `linux_effective_uid()` | Linux | UID efetivo |
| 1417 | `linux_effective_gid()` | Linux | GID efetivo |
| 1418 | `linux_boottime_ns()` | Linux | CLOCK_BOOTTIME em ns, incluindo suspensão |
| 1419–1421 | `linux_load_1m_milli()`, `linux_load_5m_milli()`, `linux_load_15m_milli()` | Linux | getloadavg × 1000, arredondado |
| 1422 | `apple_physical_memory()` | macOS/iOS | sysctl hw.memsize, bytes |
| 1423 | `apple_logical_cpu_count()` | macOS/iOS | sysctl hw.logicalcpu |
| 1424 | `apple_physical_cpu_count()` | macOS/iOS | sysctl hw.physicalcpu |
| 1425 | `apple_uptime_raw_ns()` | macOS/iOS | CLOCK_UPTIME_RAW em ns |
| 1426 | `android_boottime_ns()` | Android | CLOCK_BOOTTIME em ns, incluindo suspensão |
| 1427 | `android_uid()` | Android | UID real do processo anfitrião |
| 1428 | `android_release_into(offset, capacity)` | Android | Propriedade da versão Android; quantidade de bytes UTF-8 |
| 1429 | `android_abi_into(offset, capacity)` | Android | Propriedade da ABI primária do dispositivo; quantidade de bytes UTF-8 |

Os ticks QPC formam um contador monotônico, não nanossegundos; use
a frequência para conversão e diferenças, sem presumir uma origem Unix.
A carga Linux descreve tarefas executáveis/ininterruptíveis, não porcentagem
de CPU. CPU e memória refletem a perspectiva do SO anfitrião, não
necessariamente limites do container ou orçamento guest. As sysctls Darwin
são de leitura e têm o tamanho verificado; podem não existir por restrição
do alvo/dispositivo. As propriedades Android são limitadas ao buffer de
propriedades legado da plataforma; valores ausentes ou grandes retornam
erro, sem sucesso truncado. A string da ABI Android descreve a ABI
primária do dispositivo, não necessariamente a arquitetura do processo.

[Exemplo avançado com a mesma fonte](../../examples/native/system_abi_advanced.mika).

## Uso real de recursos POSIX

`System::process_usage()` retorna o record `ProcessUsage`, com snapshot de getrusage do processo hospedeiro atual: status, user_nanos, kernel_nanos, peak_resident_bytes (RSS máximo, convertido da unidade do SO), minor_faults, major_faults, voluntary_switches, involuntary_switches, block_inputs e block_outputs. Os últimos seis campos são contadores do kernel, não bytes. `System::filesystem_usage(path)` usa statvfs em caminho absoluto explícito; retorna FilesystemUsage com status, block_bytes, total_bytes, free_bytes, available_bytes, total_inodes e available_inodes. Não lê conteúdo de arquivos. Status 0 é sucesso; se negativo, os demais campos são zero. Linux, Android, macOS e iOS têm implementação POSIX; Windows e outros alvos retornam -11 (não suportado). O processo medido no AOT hospedado é o broker, não o convidado PE/ELF.

- `system_process_usage_into(offset,capacity)`: operação 1430, escreve exatamente 72 bytes com os nove valores (sem status) i64 little-endian na ordem descrita.
- `system_filesystem_usage_into(path_offset,path_length,offset,capacity)`: operação 1431, escreve 48 bytes com os seis valores i64 na ordem descrita. Entrada UTF-8 de até 4096 bytes; erros não alteram a saída.

```mika
import { System, ProcessUsage, FilesystemUsage } from @system
func main() {
    usage = System::process_usage()
    if usage.status == 0 { println(usage.peak_resident_bytes) }
    disk = System::filesystem_usage(System::current_directory())
    if disk.status == 0 { println(disk.available_bytes) }
}
```

## Selecionar uma foto

Com `--services`, consulte `System::has_image_picker()` antes de chamar `System::pick_image()` ou seu equivalente `System::open_gallery()`. Ambos aguardam uma imagem e retornam o caminho ou texto vazio em caso de cancelamento ou erro. A disponibilidade do seletor não implica permissão para ler a galeria.

`System::pick_image_into(output)` recebe um Buffer gravável e retorna a quantidade de bytes UTF-8. Em caso de sucesso, ajuste o tamanho do buffer a essa quantidade. Zero indica cancelamento. Os erros são argumentos inválidos (-1), falha do sistema (-5), espaço insuficiente (-6), seletor indisponível (-8), UTF-8 inválido (-10) e acesso negado (-13).

O Windows usa o diálogo do sistema via Windows PowerShell. O Linux precisa de sessão gráfica e Zenity ou KDialog. O macOS aceita o seletor de linha de comando ou NSOpenPanel. No iOS e Android, integre os [adaptadores nativos](../../examples/gallery/README.md) e execute a VM fora da thread da interface. O usuário libera apenas a foto escolhida. Os adaptadores retornam cópias temporárias. Na linha de comando do desktop, o caminho aponta para o original.
