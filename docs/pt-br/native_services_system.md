# Biblioteca native_system: tempo e sistema

[English](../en/native_services_system.md) · [Referência do repositório](../native_services_system.md)

A biblioteca `native_system` fornece horário civil, relógio monotônico, espera, informações do processo e caminhos reais do hospedeiro. Funciona no interpretador, VM com verificação de ownership, JIT Cranelift e AOT hospedado Windows PE/Linux ELF. Não modifica o mecanismo de tempo do AOT independente. Veja o [guia de serviços](native-services.md). O JIT exige a feature jit. Argumentos e retornos são int (i64); os textos são gravados no banco binário verificado de 1 MiB.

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

### Exemplo: tempo decorrido e informações reais do hospedeiro

```mika
import { monotonic_ns, system_sleep_ms, wall_ms, process_id, available_parallelism } from native_system

func main() {
    start = monotonic_ns()
    if system_sleep_ms(30) == 0 {
        finish = monotonic_ns()
        println(finish - start >= 30000000)
    }
    println(wall_ms())
    println(process_id())
    println(available_parallelism())
}
```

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
separado de `native_io`. O serviço não modifica globalmente processo, ambiente
ou diretório de trabalho.

### Exemplo: imprimir caminhos e plataforma

```mika
import { current_dir, platform, architecture } from native_system
import { stdout_write, stdout_flush } from native_io

func main() {
    n = current_dir(0,4096)
    if n >= 0 {
        stdout_write(0,n)
        println("")
    }
    os_len = platform(4096,64)
    if os_len >= 0 {
        stdout_write(4096,os_len)
        println("")
    }
    arch_len = architecture(4160,64)
    if arch_len >= 0 {
        stdout_write(4160,arch_len)
        println("")
    }
    stdout_flush()
}
```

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
