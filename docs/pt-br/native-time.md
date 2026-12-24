# Tempo no nativo

[English](../en/native-time.md)

O compilador Astra direto aceita os imports nomeados de time deste guia
em Linux x86-64 ELF e Windows x86-64 PE. Os executáveis utilizam os
relógios e as primitivas de espera do sistema operacional, sem runtime
do Rust, fallback para VM ou relógio simulado.

## Relógios e espera reais

| Função | Significado |
| --- | --- |
| now_secs(), now_ms(), now_nanos() | Segundos, milissegundos ou nanossegundos não negativos desde o Unix epoch |
| mono_ms(), mono_nanos() | Milissegundos ou nanossegundos de uma origem monotônica não especificada |
| sleep_secs(s), sleep_ms(ms), sleep_nanos(ns) | Bloqueia a thread atual pelo menos pela duração não negativa indicada |
| iso8601(secs), now_iso() | Texto UTC YYYY-MM-DDTHH:MM:SSZ, anos 0000 a 9999 |

Linux chama clock_gettime com CLOCK_REALTIME ou CLOCK_MONOTONIC; nanosleep
repete o tempo restante quando interrompido. Windows usa
GetSystemTimePreciseAsFileTime (Windows 8 ou posterior),
QueryPerformanceCounter/QueryPerformanceFrequency e Sleep com prazo
monotônico verificado. FILETIME tem unidades de 100 ns; o retorno em
nanossegundos não promete resolução real de cada nanossegundo. O
escalonador pode atrasar o retorno de sleep. Falha do relógio, duração
negativa, ano UTC fora do intervalo ou overflow encerram o processo
nativo. O relógio de parede pode retroceder se ajustado. Não compare
origens monotônicas de processos diferentes nem trate-as como Unix time.

Cada operação usa somente a pilha da própria thread, inclusive quando
chamada por workers nativos reais. Relógios e sleep são efeitos e não
podem cumprir um contrato Pure. Formatar um timestamp informado e fazer
aritmética verificada de durações é determinístico.

## Registros tipados concretos

O nativo fornece Duration (nanossegundos i64 não negativos), Instant
(leitura monotônica) e SystemTime (nanossegundos Unix). São tipos distintos.
Use as seguintes funções nomeadas:

| Função | Resultado |
| --- | --- |
| duration_from_secs(s), duration_from_millis(ms), duration_from_nanos(ns) | Duration |
| duration_as_secs(d), duration_as_millis(d), duration_as_nanos(d) | int, arredondado para baixo |
| duration_add(a,b), duration_sub(a,b) | Duration; overflow e duração negativa trap |
| instant_now() | Instant |
| instant_elapsed(i), instant_duration_since(later,earlier) | Duration; ordem invertida trap |
| instant_add(i,d) | Instant |
| system_time_now() | SystemTime |
| system_time_since_epoch(t), system_time_duration_since(later,earlier) | Duration |
| sleep_duration(d) | void |

Importar Duration, Instant ou SystemTime explicitamente habilita construtores associados Duration::from_millis(60), Instant::now() e SystemTime::now(), além dos métodos as_millis/as_nanos/as_secs, elapsed/duration_since e since_epoch. As funções livres verificadas também podem ser importadas pelo nome.

São registros concretos verificados, não a ABI de std::time do Rust.
As operações públicas validam os campos recebidos. O limite de i64
nanossegundos equivale a aproximadamente 292 anos (Unix em nanossegundos
até cerca de 2262); as leituras em segundos e milissegundos usam sua faixa
maior diretamente. Os novos helpers tipados são específicos do AOT direto:
não estão disponíveis na VM, JIT, no transpiler Rust ou nos locks de fonte
nativos. Os helpers escalares existentes de Rust/VM continuam separados,
inclusive o comportamento original de mono_ms e sleep negativo.

## Execute o exemplo nativo real

```sh
astra native examples/native/time.mika --target windows-x86_64 -o time.exe
# Linux: astra native examples/native/time.mika --target linux-x86_64 -o time
```

O [exemplo](../../examples/native/time.mika) mede duração tipada e espera
real nos dois alvos.
