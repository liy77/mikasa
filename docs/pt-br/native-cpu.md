# Informações e afinidade de CPU (@cpu)

[English](../en/native-cpu.md)

A biblioteca CPU fornece contadores reais do hospedeiro, metadados de
processador, arquitetura/recursos do runtime e afinidade da thread chamadora.
Usa sysinfo e chamadas nativas verificadas e restritas do Windows/Linux, não
leituras simuladas, comandos de shell ou transpilação Rust. Importe funções
brutas ou a classe estática `Cpu` de `@cpu`, e `Buffer` de `@buffer`.
Há um estado de amostragem por execução, criado sob demanda. A classe não
exige instância, identificador ou deslocamentos brutos.

As informações da CPU hospedeira funcionam na VM Astra, fonte com ownership
verificado, JIT Cranelift (exige jit) e AOT PE/ELF hospedado pelo runtime
compartilhado. O AOT hospedado informa a CPU do **hospedeiro do broker**,
inclusive quando --wsl executa um convidado ELF; não deve fixar a thread do
broker fingindo fixar a CPU do convidado. As operações de afinidade são
portanto desativadas explicitamente no AOT hospedado. O AOT independente
não executa esse serviço com broker. A afinidade só está disponível onde
o SO atual pode ser consultado e restaurado de forma confiável: Linux e
Windows de um único grupo de processadores, na thread de execução do
interpretador/owned/JIT. macOS e outros hospedeiros sem suporte à afinidade
retornam indisponível, sem simular fixação. As rotas de serviço Windows e Linux
foram testadas; macOS/dispositivos móveis não foram validados.

```sh
astra run examples/native/cpu_services.mika
astra run --owned examples/native/cpu_services.mika
astra jit examples/native/cpu_services.mika
astra native-services examples/native/cpu_services.mika
```

## Uso, topologia e detecção de recursos

O **índice de amostra** de CPU lógica identifica uma entrada na tabela de CPU
atual de sysinfo, não um ID de processador para afinidade. As contagens física
e lógica descrevem a topologia informada pelo SO; o paralelismo disponível é a
estimativa do runtime de paralelismo lógico disponível (pode refletir afinidade,
cotas e restrições). A API não expõe mapas de pacote/socket, cache, NUMA nem
recursos físicos por núcleo. A linha da CPU inclui sample_index, name, brand,
vendor_id, frequency_mhz e usage_basis_points, com null quando o dado está
ausente. Frequência é o MHz informado pelo SO, não garantia de clock instantâneo
nem de overclock. Frequência indisponível retorna -11, nunca número inventado.

O uso é calculado por sysinfo a partir de amostras reais sucessivas. A primeira
estabelece a referência; chame refresh após MINIMUM_CPU_UPDATE_INTERVAL do
SO. refresh retorna -12 se o intervalo ainda não decorreu. Cpu::sample()
repete tentativas a cada 50 ms (até 40 esperas, aproximadamente dois segundos
mais o trabalho), retornando o primeiro status diferente de -12. Usa espera
real do hospedeiro, sem espera ocupada ou utilização simulada. Os pontos-base
de uso vão de 0 a 10000 (3550 = 35,50%); antes de uma amostra válida, o uso
retorna -12 e aparece como null no JSON. A atualização modifica o snapshot
armazenado; consultas não fabricam amostras novas. O snapshot contém
arquitetura do hospedeiro e do runtime, contagens, uso global, disponibilidade
da amostra, intervalo mínimo, lista de recursos e a tabela completa de CPUs.

A lista de recursos é um conjunto limitado de detecções positivas no runtime,
não uma enumeração CPUID completa nem mapa por núcleo. x86/x86-64 verifica
família SSE, AVX, AVX2, AVX512F/BW/VL, FMA, AES, PCLMULQDQ, POPCNT, BMI1/2,
LZCNT, ADX, RDRAND, RDSEED e SHA pela detecção em runtime do Rust.
AArch64 consulta FP, NEON, AES, SHA2, CRC, LSE, DOTPROD e SVE quando compilado.
Outras arquiteturas têm lista vazia. Ausência significa que o detector não
informou o recurso, não necessariamente que o hardware seja incapaz.

### Exemplo: amostra real e snapshot JSON

```mika
import { Cpu } from @cpu
import { Buffer } from @buffer

func main() {
    println(Cpu::logical_count())
    println(Cpu::physical_count())
    println(Cpu::available_parallelism())
    if Cpu::sample() == 0 {
        println(Cpu::usage_bps())
        println(Cpu::core_usage_bps(0))
    }
    snapshot = Buffer::alloc(262144)
    if Cpu::snapshot(snapshot) >= 0 {
        println(snapshot.to_string())
    }
    snapshot.free()
}
```

## Política de afinidade da thread

Consulte apenas a thread atual do serviço e a máscara do processo hospedeiro
(Windows) ou da thread principal do processo hospedeiro (Linux). Linux possui
afinidade por thread, não uma máscara comum a todo o processo. A lista contém
IDs reais de CPU lógica do SO em palavras i64 assinadas little-endian; não são
índices dos metadados de CPU. A interface gerenciada lê a lista via Buffer,
ou first_allowed_core() retorna diretamente um ID de CPU elegível real.

pin(id) e set_affinity(ids) selecionam apenas um subconjunto explícito da máscara
original da thread chamadora nesta execução. Não há ID de processo ou thread
arbitrário, alteração global do processo, mudança de prioridade/tempo real
nem controle de clock ou tensão. IDs duplicados, negativos, listas vazias ou
acima de 1024 IDs são rejeitados; IDs fora da máscara salva retornam -3. O
serviço verifica a máscara real do SO após alterar, sem aceitar silenciosamente
um subconjunto reduzido pelo SO. Se a verificação falhar, tenta reverter à
máscara anterior e retorna -5. restore_affinity() restaura a máscara original e
verifica a restauração; ao destruir o estado na mesma thread, também tenta
restaurar da melhor forma possível. Recomenda-se restauração explícita porque
alterações externas de cpuset/permissões podem impedir o retorno à máscara
anterior. Se a execução mudar para outra thread após fixar afinidade, chamadas
de afinidade falham como não suportadas em vez de modificar outra thread.
Novas threads do SO podem herdar afinidade conforme suas regras de escalonamento.

Windows usa as funções documentadas GetThreadGroupAffinity,
SetThreadGroupAffinity e GetProcessAffinityMask apenas quando o SO informa um
único grupo de processadores. Múltiplos grupos são rejeitados porque restaurar
a máscara de apenas um grupo pode perder o escalonamento entre grupos no
Windows 11. Linux usa sched_getaffinity e sched_setaffinity para a thread
chamadora; máscaras do kernel muito grandes que não caibam em libc cpu_set_t
retornam erro do SO. Consulte [grupos de processadores Windows](https://learn.microsoft.com/en-us/windows/win32/procthread/processor-groups),
[SetThreadGroupAffinity](https://learn.microsoft.com/en-us/windows/win32/api/processtopologyapi/nf-processtopologyapi-setthreadgroupaffinity)
e [chamadas de afinidade Linux](https://man7.org/linux/man-pages/man2/sched_getaffinity.2.html).
Consultas e alterações de afinidade no AOT hospedado e em plataformas sem
suporte retornam -13, e affinity_supported() é 0. Isso evita confundir a
máscara de CPU do broker com a do convidado.

### Exemplo: selecionar e restaurar explicitamente uma CPU elegível

```mika
import { Cpu } from @cpu

func main() {
    if Cpu::affinity_supported() == 1 {
        id = Cpu::first_allowed_core()
        if id >= 0 {
            status = Cpu::pin(id)
            println(status)
            if status == 0 {
                // Work on the chosen CPU; restore before returning.
                println(Cpu::first_allowed_core())
            }
            println(Cpu::restore_affinity())
        }
    } else {
        println("Affinity control unavailable in this execution mode.")
    }
}
```

## API da classe gerenciada

Todos os métodos são estáticos. Métodos inteiros retornam o valor/status
diretamente. Métodos de Buffer retornam os bytes escritos e truncam a saída
no sucesso, deixando o Buffer intacto em caso de erro do serviço. Texto/JSON
é UTF-8 estrito; saída de afinidade é binário i64 LE assinado. Libere cada
Buffer; CPU não possui identificador próprio a fechar.

| Método Cpu | Resultado |
|---|---|
| refresh(), sample() | Atualização sem bloqueio ou espera limitada por amostra real de uso |
| logical_count(), physical_count(), available_parallelism() | Contagens |
| usage_bps(), core_usage_bps(index), core_frequency_mhz(index) | Uso ou frequência informada |
| core_name(index, Buffer), core_brand(index, Buffer), core_vendor(index, Buffer) | Metadados UTF-8 |
| architecture(Buffer), features(Buffer) | Arquitetura do runtime / JSON de recursos |
| snapshot(Buffer), core(index, Buffer) | Snapshot completo / JSON de uma CPU |
| thread_affinity(Buffer), process_affinity(Buffer) | IDs reais de afinidade |
| first_allowed_core() | Primeiro ID elegível de CPU ou erro negativo |
| pin(id), set_affinity(ids: Vec<int>), restore_affinity() | Seleção e restauração da thread chamadora |
| affinity_supported() | 1 suportado, 0 não suportado ou erro negativo do SO |

## API bruta completa

| Op | Assinatura (retorna int) | Sucesso |
|---|---|---|
| 940 | `cpu_refresh()` | Atualiza amostra; 0 quando há nova amostra de uso, senão -12 |
| 941 | `cpu_logical_count()` | Quantidade de CPUs lógicas do hospedeiro |
| 942 | `cpu_physical_count()` | Quantidade de núcleos físicos do SO ou -11 |
| 943 | `cpu_available_parallelism()` | Paralelismo lógico disponível ao processo/thread do serviço |
| 944 | `cpu_global_usage_bps()` | Uso global da CPU em pontos-base |
| 945 | `cpu_core_usage_bps(index: int)` | Uso da CPU lógica pelo índice em pontos-base |
| 946 | `cpu_core_frequency_mhz(index: int)` | Frequência da CPU pelo índice em MHz ou -11 |
| 947 | `cpu_core_name(index: int, offset: int, capacity: int)` | Bytes do nome da CPU lógica pelo índice |
| 948 | `cpu_core_brand(index: int, offset: int, capacity: int)` | Bytes da marca da CPU |
| 949 | `cpu_core_vendor(index: int, offset: int, capacity: int)` | Bytes do ID de fabricante da CPU |
| 950 | `cpu_architecture(offset: int, capacity: int)` | Bytes da arquitetura do runtime |
| 951 | `cpu_features_json(offset: int, capacity: int)` | Array JSON de recursos detectados no runtime |
| 952 | `cpu_snapshot_json(offset: int, capacity: int)` | Snapshot JSON de topologia, uso amostrado e recursos |
| 953 | `cpu_core_json(index: int, offset: int, capacity: int)` | JSON dos metadados de uma CPU lógica |
| 954 | `cpu_thread_affinity(offset: int, capacity: int)` | IDs de afinidade da thread chamadora em palavras i64 LE assinadas; bytes |
| 955 | `cpu_process_affinity(offset: int, capacity: int)` | Máscara do processo (Windows), thread principal (Linux); bytes |
| 956 | `cpu_pin(core_id: int)` | Fixa a thread chamadora em um ID de CPU permitido; 0 |
| 957 | `cpu_set_affinity(ids: int, count: int)` | Define afinidade da thread para count IDs i64 LE únicos do banco; 0 |
| 958 | `cpu_restore_affinity()` | Restaura máscara original da thread chamadora; 0 |
| 959 | `cpu_affinity_supported()` | 1 suportado, 0 não suportado explicitamente, erro negativo |

## Códigos de erro e limites

| Valor | Significado |
|---|---|
| -1 | Faixa, índice, quantidade ou argumento reservado inválido |
| -3 | Permissão negada ou ID de CPU fora da máscara original elegível |
| -5 | Falha do SO de afinidade/paralelismo ou falha ao verificar máscara |
| -6 | Buffer de saída insuficiente; banco intacto |
| -9 | Limite numérico ou do serviço excedido |
| -11 | CPU/leitura de metadados indisponível |
| -12 | Amostra de uso indisponível ou intervalo de atualização não decorreu |
| -13 | Afinidade não suportada (inclusive AOT hospedado), ou execução mudou de thread |

Operações desconhecidas causam erro de execução. A área direta do banco é limitada
a 1 MiB e o pool de Buffer gerenciado a 31 MiB. A saída informa o comprimento
em bytes explicitamente, sem NUL final. O serviço de CPU não enumera processos
arbitrários nem altera frequência de clock, tensão, configuração de boot,
prioridade ou afinidade global do sistema. Use programas confiáveis; execução
protegida e contratos Pure não concedem esses efeitos nativos. Veja
[serviços compartilhados](native-services.md).

### Consulta de recursos do processador

`Cpu::has_feature(name)` consulta a detecção real do runtime para x86/x86-64/AArch64, sem análise de JSON. Retorna 1 quando disponível, 0 para recurso conhecido mas indisponível, -1 para nome inválido e -13 para arquitetura sem suporte. Nomes aceitos são os mesmos do catálogo de detecção: sse, sse2, sse3, ssse3, sse4.1, sse4.2, popcnt, aes, pclmulqdq, avx, avx2, fma, bmi1, bmi2, lzcnt, adx, rdrand, rdseed, sha, avx512f, avx512bw, avx512vl, fp, neon, sha2, crc, lse, dotprod e sve. A consulta descreve o host, não a arquitetura do código convidado.

`cpu_has_feature(offset,size)` (operação 1432) aceita o nome ASCII de 1 a 32 bytes no banco de bytes e devolve o mesmo status.

```mika
import { Cpu } from @cpu
func main() {
    if Cpu::has_feature("avx2") == 1 { println("AVX2") }
}
```
