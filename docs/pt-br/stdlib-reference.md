# Referência de funções da biblioteca padrão

Escolha o módulo e depois confira o backend. Cada assinatura aponta à declaração; assinaturas da ponte Rust são identificadas e não são sintaxe Mikasa.

Os imports reservados de bibliotecas Mikasa usam `@`: `@std`, `@quic`, `@mqtt`, `@tcp`, `@udp`, `@io`, `@http`, `@buffer`, `@data`, `@system`, `@tls`, `@net` e os demais módulos nomeados (por exemplo `@time`, `@sync`, `@atomic`). Nomes sem `@`, como `from fs` ou `from mika`, são erros de compilação; `@http_legacy` e `@net_legacy` selecionam as APIs antigas `http` e `net`. `@std` é a biblioteca Mikasa (`mika`/`cstd`), não o `std` do Rust. `dbg` e derives fazem parte da sintaxe, sem import; os módulos de arquivo continuam usando caminhos explícitos.

## Como importar e executar

```mika
import { portable_scalar_count } from @portable_data

func main() {
    match portable_scalar_count("café") {
        Ok(count) => { println(count) },
        Err(code) => { println(code) },
    }
}
```

O exemplo conta quatro escalares Unicode, não cinco bytes UTF-8. Imports nomeados como portable_data são diferentes de imports de arquivos com caminho relativo entre aspas. As declarações abaixo preservam a grafia original, inclusive a sintaxe antiga de retorno.

## Escolha a rota de execução

A transpilação Rust pode vincular crates do host. A VM comum do Astra pode chamar funções do host; artefatos verificados têm regras mais restritas. O AOT direto emite um programa para o alvo; um perfil AOT com host não é independente. O JIT opcional compila um subconjunto verificado. Declaração, parse ou emissão de artefato não provam execução em todas as rotas.

- [Serviços nativos compartilhados: TCP/UDP, MQTT, QUIC, TLS, HTTP, I/O, dados e sistema](native-services.md)

- [Matriz de dados e perfis com host](https://github.com/liy77/mikasa/blob/main/docs/pt-br/stdlib-data-io.md)
- [Garantias da VM verificada](https://github.com/liy77/mikasa/blob/main/docs/pt-br/checked-programs.md)
- [JIT opcional e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-jit.md)
- [HTTP com permissões explícitas](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-guarded-http.md)
- [Acesso a arquivos com limites e erros](https://github.com/liy77/mikasa/blob/main/docs/pt-br/portable-files.md)

## Índice de módulos

- [dbg](#dbg)
- [atomic](#atomic)
- [sync](#sync)
- [cmp](#cmp)
- [num](#num)
- [asm](#asm)
- [bits](#bits)
- [collections](#collections)
- [generic_collections](#generic_collections)
- [iter](#iter)
- [convert](#convert)
- [slice](#slice)
- [mem](#mem)
- [alloc](#alloc)
- [ptr](#ptr)
- [ascii](#ascii)
- [char](#char)
- [str](#str)
- [hash](#hash)
- [array](#array)
- [vec](#vec)
- [option](#option)
- [result](#result)
- [default](#default)
- [ops](#ops)
- [fmt](#fmt)
- [primitive](#primitive)
- [error](#error)
- [panic](#panic)
- [derives](#derives)
- [mika](#mika)
- [fs](#fs)
- [time](#time)
- [net](#net)
- [http](#http)
- [url](#url)
- [ws](#ws)
- [json](#json)
- [csv_text](#csv_text)
- [kv](#kv)
- [text_data](#text_data)
- [crypto](#crypto)
- [pqc](#pqc)
- [reflect](#reflect)
- [zlib_bytes](#zlib_bytes)
- [portable_data](#portable_data)
- [grep](#grep)
- [awk](#awk)
- [fd](#fd)
- [du](#du)
- [jq](#jq)
- [csv](#csv)
- [native_base64](#native_base64)
- [zlib](#zlib)
- [std/utf8.mika](#stdutf8mika)
- [std/bounded_map.mika](#stdbounded_mapmika)
- [std/portable_csv_table.mika](#stdportable_csv_tablemika)
- [std/portable_json.mika](#stdportable_jsonmika)
- [std/portable_json_document.mika](#stdportable_json_documentmika)

## dbg

Diagnostico em stderr que preserva o valor: dbg(valor) ou dbg!(valor). Rust e VM comum aceitam argumentos multiplos; AOT direto aceita zero ou um escalar (incluindo f32/f64) ou registro compativel com derive Debug. O JIT mantem seu modelo escalar existente. Handles/tuplas nao suportados sao rejeitados nos backends compilados. Exige io.

[Guia de depuracao](https://github.com/liy77/mikasa/blob/main/docs/debugging-library.md)

## atomic

Tipos atomicos reais no backend Rust: `AtomicInt`, `AtomicUInt`, `AtomicBool`, `AtomicPtr<T>`, variantes de tamanho inteiro, `Ordering`, `fence` e `compiler_fence`. Respeitam a ordenacao de memoria do Rust. O AOT x86-64 oferece banco SeqCst com 64 celulas e indice verificado: atomic_load/store/swap/fetch_add/fetch_sub/compare_exchange/fence. Threads AOT reais compartilham o banco; tipos atomicos genericos e banco na VM/JIT ainda sao rejeitados.

As variantes Relaxed/Acquire de leitura e Relaxed/Release de escrita tambem existem como funcoes nomeadas; veja [concorrencia](concurrency.md).

[Declaracoes atomicas (Rust)](https://github.com/liy77/mikasa/blob/main/std/atomic.rs)

## sync

AOT x86-64 direto suporta threads reais, ate 64 workers com pilhas sob demanda, primitivas escalares e guardas Mutex/RwLock RAII nao copiaveis. Arc tipado de dados imutaveis aceita int, bool, string, Vec<int> e Vec<bool>, com move, clone/drop e transferencia para workers nomeados. Nao implica Send/Sync Rust arbitrario, transferencia de guardas ou unwind generico. VM/JIT/ownership verificado nao aceitam esses imports nativos.

[Guia de concorrencia](https://github.com/liy77/mikasa/blob/main/docs/concurrency.md) · [Declaracoes (Rust)](https://github.com/liy77/mikasa/blob/main/std/sync.rs)

## cmp

Comparacao portavel entre inteiros de 64 bits com sinal.

- [`func int min(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/cmp.mika#L3)
- [`func int max(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/cmp.mika#L8)
- [`func int compare(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/cmp.mika#L14)
- [`func Result<int,int> clamp(value: int, lower: int, upper: int)`](https://github.com/liy77/mikasa/blob/main/std/cmp.mika#L21)


## num

Aritmetica inteira portavel checada e saturada. Err(1) indica overflow, Err(2) divisor zero e Err(3) expoente invalido.

- [`func Result<int,int> checked_add(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L4)
- [`func Result<int,int> checked_sub(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L10)
- [`func Result<int,int> checked_mul(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L29)
- [`func Result<int,int> checked_div(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L34)
- [`func Result<int,int> checked_rem(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L40)
- [`func Result<int,int> checked_neg(value: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L46)
- [`func Result<int,int> checked_abs(value: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L51)
- [`func Result<int,int> checked_pow(base: int, exponent: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L56)
- [`func int saturating_add(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L75)
- [`func int saturating_sub(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L81)
- [`func int saturating_mul(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L87)
- [`func int saturating_neg(value: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L95)
- [`func int saturating_abs(value: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L100)

[Guia numerico](https://github.com/liy77/mikasa/blob/main/docs/stdlib-numeric.md)

## asm

Use `assemble_target` para montar código de máquina e `assemble_wat` para WebAssembly. Ambas devolvem os bytes em ordem de emissão. Native, VM, JIT e Rust gerado usam o mesmo montador, sem @js. A montagem não executa o código gerado.

- [`func Result<Vec<int>,int> assemble_target(target: &str, source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_wat.mika#L35)
- [`func Result<Vec<int>,int> assemble_wat(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_wat.mika#L27)
- [`func Result<Vec<int>,int> assemble_component(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_wat.mika#L31)

### Arquiteturas

`assemble_target("arm64", "mov x0, #3; again: sub x0, x0, #1; cbnz x0, again; ret")` resolve o rótulo local e gera 16 bytes. Use uma instrução por linha ou separe por ponto e vírgula. O montador aceita trechos sem retorno final.

| Alvo | Exemplos de recursos |
| --- | --- |
| x86, x64 | Pilha, endereçamento indexado e saltos. Em x64, SSE, AVX e AVX-512 |
| arm32, thumb | A32 e Thumb, registradores, pilha e desvios |
| arm64 | AArch64, ponto flutuante, NEON e SVE |
| rv32, rv64 | RISC-V, instruções inteiras, ponto flutuante e vetores |

A cobertura de instruções segue [asm-kit 0.3](https://docs.rs/asm-kit/0.3.0/asm_kit/). O resultado é binário bruto, sem linkedição. O alvo seleciona a codificação dos bytes. Para compilar o próprio programa Mikasa, use `mikasa build`.

### Montadores compactos

Estas funções continuam disponíveis para AOT independente. Aceitam até 65.536 bytes de entrada. As regras de retorno e operandos abaixo se aplicam a elas.

- [`func Result<Vec<int>,int> assemble_x64(src: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm.mika#L287)
- [`func Result<Vec<int>,int> assemble_wasm_fn(src: &str, params: int, locals: int, bits: int)`](https://github.com/liy77/mikasa/blob/main/std/asm.mika#L641)
- [`func Result<Vec<int>,int> assemble_wasm(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm.mika#L821)
- [`func Result<Vec<int>,int> assemble_arm64(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_targets.mika#L219)
- [`func Result<Vec<int>,int> assemble_arm32(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_targets.mika#L222)
- [`func Result<Vec<int>,int> assemble_riscv64(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_targets.mika#L225)

### x86-64 · Intel

Escreva o destino primeiro. Teste `mov r8, 7; mov rax, 6; imul rax, r8; ret`. Os 16 registradores gerais aceitam nomes de 32 e 64 bits. Combine registradores da mesma largura. Imediatos usam i32 com sinal, exceto `mov r64, imm64` (i64 com sinal) e contagens de deslocamento (0–255). Use uma base de 64 bits e um deslocamento opcional i32, como em `mov eax, [r12 + 8]` ou `mov [rsp], rax`.

Instruções aceitas · `mov`, `add`, `or`, `adc`, `sbb`, `and`, `sub`, `xor`, `cmp`, `test`, `imul`, `lea`, `inc`, `dec`, `neg`, `not`, `push`, `pop`, `shl`, `shr`, `sar`, `rol`, `ror`, `ret`, `nop`, `cqo`, `cdq`, `idiv`, `div`, `mul`, `jmp`, `call`, `jo`, `jno`, `jb`, `jae`, `je`, `jne`, `jbe`, `ja`, `js`, `jns`, `jp`, `jnp`, `jl`, `jge`, `jle`, `jg`, `jz`, `jnz`, `sal`, `jc`, `jnc`.

Termine com `ret`. Rótulos diferenciam maiúsculas e minúsculas e terminam com dois-pontos. Saltos usam rel32 com até 256 rótulos, 64 bytes por nome e 1.024 referências. A saída é código de máquina bruto. Quem chama responde pela convenção de chamada, pelos endereços válidos, pelo equilíbrio da pilha e pelo fluxo. Não há arquivos objeto, linkedição ou execução automática.

### SIMD · x86-64

Use dois registradores XMM (0–15) para SSE. Os sufixos ps, pd, ss e sd selecionam vetores f32, vetores f64, escalares f32 e escalares f64. Teste `addps xmm0, xmm1` ou `sqrtsd xmm0, xmm1`. AVX usa três registradores da mesma largura, por exemplo `vaddps ymm0, ymm1, ymm2`. Sem operandos vetoriais de memória ou AVX-512.

SSE · `add sub mul div min max sqrt` × `ps pd ss sd`, `and andn or xor` × `ps pd`, `movaps movups movapd movupd movss movsd movdqa movdqu paddb paddw paddd paddq psubb psubw psubd psubq pmullw pand por pxor pcmpeqd pcmpgtd`.

AVX · `vadd vsub vmul vdiv vmin vmax vand vandn vor vxor` × `ps pd`.

### ARM · RISC-V

Os montadores de largura fixa retornam instruções em ordem little-endian. Use registradores em minúsculas. Todos aceitam nop e exigem ret ao final. Não resolvem símbolos nem fazem linkedição.

**ARM64 (AArch64)** usa x0–x30 ou w0–w30. Use mov (registrador ou imediato de 16 bits sem sinal), add/sub (registrador ou imediato de 12 bits sem sinal), mul, and, orr e eor. Use fadd, fsub, fmul e fdiv com s0–s31, d0–d31 ou NEON v0.4s–v31.4s. NEON também aceita add e sub de inteiros.

**ARM32 (A32)** usa r0–r14. Use mov, add, sub, and, orr ou eor com registrador ou imediato de 8 bits sem sinal, mul com registradores e bx lr ou ret para finalizar.

**RISC-V (subconjunto RV64IM)** usa x0–x31, zero, ra e a0–a7. Aceita add, sub, mul, and, or, xor, sll, srl, sra, slt, sltu e imediatos com sinal de 12 bits em addi, andi, ori e xori.

### WebAssembly Text e Component Model

`assemble_wat` aceita tanto `(module …)` quanto `(component …)`. Use `assemble_component` para exigir um componente. Um módulo comum nesse caso devolve Err(2). O parser wat e o validador wasmparser verificam tipos, importações, exportações, instâncias, módulos internos e a ABI canônica. Erros de validação devolvem Err(4).

O exemplo `assembly_component.mika` usa `canon lift` para expor um retorno i32 como s32. No playground, edite a interface e confira as contagens públicas. Baixe o componente validado para uso em um runtime compatível. O playground só executa módulos do núcleo compatíveis com a prévia.

Texto e binário WAT podem ultrapassar 64 KiB. O tamanho depende da memória disponível. Em Native, VM e JIT a região de transferência compartilha até 31 MiB com outros buffers. A prévia hexadecimal exibe os primeiros 4 KiB e preserva o arquivo inteiro no download.

```sh
mikasa run examples/native/assembly_component.mika
astra run examples/native/assembly_component.mika
mikasa jit examples/native/assembly_component.mika
astra jit examples/native/assembly_component.mika
```

[assembly_component.mika](https://github.com/liy77/mikasa/blob/main/examples/native/assembly_component.mika) · [assembly_wat.mika](https://github.com/liy77/mikasa/blob/main/examples/native/assembly_wat.mika) · [assembly_targets.mika](https://github.com/liy77/mikasa/blob/main/examples/native/assembly_targets.mika)

### WebAssembly · sintaxe abreviada para inteiros

`assemble_wasm` gera um módulo que exporta `run() -> i32`. Use `assemble_wasm_fn` com 0–16 parâmetros e 0–64 variáveis locais extras iniciadas em zero. Os parâmetros ocupam os primeiros índices locais. Todos têm a largura do retorno (32 ou 64). Por exemplo, `assemble_wasm_fn("local.get 0 local.get 1 i64.add", 2, 0, 64)` exporta uma soma de dois i64. Deixe exatamente um valor do tipo declarado na pilha.

Use o prefixo `i32.` ou `i64.` nestas operações · `const eqz eq ne lt_s lt_u gt_s gt_u le_s le_u ge_s ge_u clz ctz popcnt add sub mul div_s div_u rem_s rem_u and or xor shl shr_s shr_u rotl rotr load store`.

`local.get local.set local.tee select drop nop block loop if else end br br_if return i32.load8_u i32.store8 i32.wrap_i64 i64.extend_i32_s i64.extend_i32_u`

Blocos não produzem valores. A pilha deve estar vazia nas fronteiras após consumir a condição i32, quando houver. A profundidade dos saltos começa em 0. Use return apenas no fim da função. Instruções de memória criam uma página privada de 64 KiB com endereços i32. Acessos inválidos e divisão por zero interrompem a execução. A sintaxe é linear para uma função, sem WAT completo, ponto flutuante ou importações.

### Erros

`Err(1)` entrada vazia ou longa demais, `Err(2)` sintaxe ou operando, `Err(3)` número, índice ou assinatura, `Err(4)` pilha, fluxo ou retorno, `Err(5)` rótulo ausente, repetido ou inválido.

## bits

Leia uma palavra de 32 bits sem sinal a partir de um deslocamento em bytes. Err(1) indica intervalo inválido de quatro bytes e Err(2) indica valor fora de 0–255 nesse intervalo.

- [`func Result<int,int> read_u32_le(data: &Vec<int>, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L148)
- [`func Result<int,int> read_u32_be(data: &Vec<int>, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L151)

- [`func int reverse_bits(value: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L117)

Operações de bits de 64 bits em complemento de dois, com índices verificados.

- [`func int count_ones(value: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L4)
- [`func int count_zeros(value: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L18)
- [`func bool is_power_of_two(value: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L22)
- [`func Result<bool,int> test_bit(value: int, index: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L47)
- [`func Result<int,int> set_bit(value: int, index: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L52)
- [`func Result<int,int> clear_bit(value: int, index: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L59)
- [`func Result<int,int> toggle_bit(value: int, index: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L66)

## collections

Algoritmos de vetores inteiros possuídos, incluindo heapsort, busca de limite inferior, reversão e deduplicação.

- [`func Vec<int> reverse_ints(values: Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/collections.mika#L3)
- [`func Vec<int> sort_unstable_ints(values: Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/collections.mika#L20)
- [`func usize lower_bound_ints(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/collections.mika#L53)
- [`func bool contains_sorted_ints(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/collections.mika#L64)
- [`func Vec<int> dedup_ints(values: Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/collections.mika#L71)

## generic_collections

HashMap, HashSet, VecDeque e ScalarIterator genericos para os tipos int/bool verificados. HashMap utiliza enderecamento aberto, marcadores de remocao e crescimento; VecDeque usa buffer circular. Exemplo verificado em PE, ELF, VM, bytecode e ownership verificado. Nao implica traits Rust arbitrarios nem adaptadores de closures. Veja [colecoes nativas](native-collections.md).

## iter

Consultas de vetores emprestados de inteiros, com resultados para vazio e ausência.

- [`func int count(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L2)
- [`func Result<int,int> position(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L12)
- [`func bool any_equal(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L23)
- [`func bool all_equal(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L32)
- [`func Result<int,int> min_value(values: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L41)
- [`func Result<int,int> max_value(values: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L52)

## convert

Verificação de intervalos com e sem sinal; conversão entre bool e int.

- [`func Result<int,int> try_i8(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L4)
- [`func Result<int,int> try_i16(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L8)
- [`func Result<int,int> try_i32(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L12)
- [`func Result<int,int> try_u8(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L16)
- [`func Result<int,int> try_u16(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L20)
- [`func Result<int,int> try_u32(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L24)
- [`func int bool_to_int(value: bool)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L28)
- [`func Result<bool,int> try_bool(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L32)

## slice

Comparações de vetores emprestados e cópias de intervalos com verificação.

- [`func bool equal_ints(a: &Vec<int>, b: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/slice.mika#L4)
- [`func bool starts_with_ints(values: &Vec<int>, prefix: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/slice.mika#L8)
- [`func bool ends_with_ints(values: &Vec<int>, suffix: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/slice.mika#L17)
- [`func Result<Vec<int>,int> copy_range_ints(values: &Vec<int>, start: usize, end: usize)`](https://github.com/liy77/mikasa/blob/main/std/slice.mika#L29)

[Guia de bibliotecas nativas](https://github.com/liy77/mikasa/blob/main/docs/pt-br/native-library-expansion.md)

## derives

Atributo explicito `#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]` nas declaracoes suportadas. Rust verifica os limites reais dos traits. Mikasa Native implementa os nove derives nomeados em registros nao genericos com int/bool ou registros escalares derivados no mesmo arquivo: defaults, copia por valor, comparacao de campos, hash estavel e debug estrutural. A interface generica de traits do Rust permanece separada; a VM comum rejeita derives explicitos.

[Guia de derives](https://github.com/liy77/mikasa/blob/main/docs/derives.md)

## mika

Console, ambiente, tempo, conversão de strings e processos. Importe de @std; os nomes mika e cstd sem @ são rejeitados. Na VM comum há definições interpretadas e operações do host.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-safety.md)

- [`func String input(prompt: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L9)
- [`func String readln()`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L17)
- [`func void exit(code: i32)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L23)
- [`func void die(msg: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L27)
- [`func void sleep_ms(ms: u64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L32)
- [`func String env(name: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L36)
- [`func bool exists(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L40)
- [`func bool is_file(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L44)
- [`func bool is_dir(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L48)
- [`func String read_file(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L52)
- [`func void write_file(path: &str, content: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L56)
- [`func String trim(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L60)
- [`func void panic_if(cond: bool, msg: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L64)
- [`func i64 read_int(prompt: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L72)
- [`func f64 read_float(prompt: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L85)
- [`func i64 now_ms()`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L98)
- [`func Vec<String> args()`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L102)
- [`func void append_file(path: &str, content: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L106)
- [`func Vec<String> list_dir(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L110)
- [`func String run(cmd: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L117)
- [`func i64 proc_spawn(program: &str, args: Vec<String>, cwd: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L137)
- [`func bool proc_write_line(handle: i64, line: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L148)
- [`func String proc_try_stdout(handle: i64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L153)
- [`func String proc_try_stderr(handle: i64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L158)
- [`func bool proc_alive(handle: i64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L163)
- [`func i64 proc_kill(handle: i64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L168)
- [`func String which(name: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L175)
- [`func Vec<String> split(s: &str, sep: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L179)
- [`func String join(parts: Vec<String>, sep: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L184)
- [`func Option<(String, String)> split_once(s: &str, sep: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L190)
- [`func Vec<String> split_words(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L196)
- [`func Option<String> strip_prefix(s: &str, prefix: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L201)
- [`func Option<String> strip_suffix(s: &str, suffix: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L205)
- [`func Option<i64> to_int(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L209)
- [`func Option<f64> to_float(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L213)
- [`func i64 rand_int(min: i64, max: i64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L217)

## fs

Operações de arquivo e diretório. As funções limitadas usam Result; read não distingue erro de arquivo vazio. Os atalhos gerais usam caminhos do host no Rust ou VM comum. As quatro funções nomeadas com limites (join_path, read_text_bounded, list_sorted, write_text_atomic) também funcionam em AOT direto x86-64 Windows/Linux e JIT com o recurso ativo; os demais atalhos de fs não estão incluídos. Programas nativos que criam workers ainda rejeitam estado compartilhado de arquivos.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/portable-files.md)

- [`func String read(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L20)
- [`func bool write(path: &str, content: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L24)
- [`func bool append(path: &str, content: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L28)
- [`func bool exists(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L32)
- [`func bool is_file(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L36)
- [`func bool is_dir(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L40)
- [`func bool mkdir(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L44)
- [`func bool remove_file(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L48)
- [`func bool remove_dir(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L52)
- [`func bool copy(src: &str, dst: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L56)
- [`func bool rename(src: &str, dst: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L60)
- [`func i64 size(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L64)
- [`func String list(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L68)
- [`func String read_lines(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L75)
- Rust: [`pub fn join_path(base: &str, relative: &str, style: &str) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/fs_portable.rs#L15)
- Rust: [`pub fn read_text_bounded(path: &str, max_bytes: i64) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/fs_portable.rs#L139)
- Rust: [`pub fn list_sorted(path: &str, max_entries: i64) -> Result<Vec<String>, String>`](https://github.com/liy77/mikasa/blob/main/std/fs_portable.rs#L165)
- Rust: [`pub fn write_text_atomic(path: &str, text: &str) -> Result<(), String>`](https://github.com/liy77/mikasa/blob/main/std/fs_portable.rs#L187)

## time

AOT direto Windows x86-64 e Linux x86-64 oferece relogios reais de parede/monotonico, sleep verificado e registros Duration, Instant e SystemTime com funcoes e metodos associados. [Guia de tempo nativo](native-time.md) lista 26 funcoes e limites. A VM comum pode usar relogio virtual; auxiliares tipados nativos sao separados.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-safety.md)

- [`func i64 now_ms()`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L15)
- [`func i64 now_secs()`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L19)
- [`func i64 now_nanos()`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L23)
- [`func void sleep_ms(ms: i64)`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L27)
- [`func void sleep_secs(s: i64)`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L33)
- [`func i64 mono_ms()`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L39)
- [`func string iso8601(secs: i64)`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L47)
- [`func string now_iso()`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L78)

## net

O modulo net tradicional usa rede do host. AOT direto x86-64 tambem oferece uma API distinta de cliente TCP/UDP IPv4 numerico limitada em [I/O nativo](astra-native-streams.md). Nao implica DNS, TLS nem servidor.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-safety.md)

- [`func String resolve(host: &str)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L20)
- [`func bool is_port_open(host: &str, port: u16)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L29)
- [`func String tcp_request(addr: &str, payload: &str)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L41)
- [`func bool tcp_send(addr: &str, payload: &str)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L62)
- [`func bool udp_send(addr: &str, payload: &str)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L72)
- [`func String udp_request(addr: &str, payload: &str)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L80)
- [`func String local_ip()`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L97)

## http

Cliente HTTP bloqueante no Rust gerado. Confira Response.status e Response.ok antes de usar o corpo. Importar http não seleciona a API restrita http_guarded.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-guarded-http.md)

- `Response`: [`func bool is_ok(&self)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L44)
- `Response`: [`func String text(&self)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L49)
- `Response`: [`func serde_json::Value json(&self)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L57)
- [`func Response fetch(method: &str, url: &str, content_type: &str, body: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L65)
- [`func Response get(url: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L107)
- [`func Response post(url: &str, content_type: &str, body: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L112)
- [`func Response post_json(url: &str, json_body: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L117)
- [`func Response put(url: &str, content_type: &str, body: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L122)
- [`func Response delete(url: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L127)
- [`func Response request(method: &str, url: &str, content_type: &str, body: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L132)
- [`func i64 get_status(url: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L138)
- [`func bool ok(url: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L143)
- [`func String get_header(url: &str, name: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L148)
- [`func bool download(url: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L157)

## url

Funções para analisar e codificar URLs. Codificar um texto não envia uma requisição.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/stdlib-data-io.md)

- [`func char hex_digit_char(n: u8)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L15)
- [`func Option<u8> hex_val(b: u8)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L23)
- [`func bool is_unreserved(b: u8)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L38)
- [`func String encode_with(s: &str, space_as_plus: bool)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L45)
- [`func String encode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L64)
- [`func String encode_component(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L71)
- [`func String decode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L78)
- [`func String query2(k1: &str, v1: &str, k2: &str, v2: &str)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L115)
- [`func String join(base: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L128)


**Codec percent estrito Native AOT** (imports nomeados, funções legadas preservadas):
`url_percent_encode(texto, form)`, `url_percent_decode(texto, form)`,
`url_percent_encode_bytes(&bytes, form)`, `url_percent_decode_bytes(&bytes, form)`.
Retornam `Result<Vec<int>,int>`; use `form = true` somente para espaços/mais
de formulários. A decodificação nunca substitui UTF-8 inválido; retorna bytes exatos,
inclusive NUL e 255. Escapes malformados retornam erro, hex minúsculo é aceito e o
encoder usa maiúsculas. Código 1: limite de entrada/saída (65.536 bytes crus, até
196.608 bytes codificados); 2: byte inválido; 3: escape percent malformado.
Converta UTF-8 validado separadamente com `utf8_from_bytes`. Veja o
[exemplo nativo standalone](../../examples/native/url_checked.mika).

## ws

Cliente ws:// sem TLS. request retorna a primeira resposta de texto; send envia um quadro e fecha. O módulo não oferece wss://.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-safety.md)

- [`func (bool, String, String) parse_ws_url(url: &str)`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L18)
- [`func String b64(bytes: &[u8])`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L39)
- [`func Vec<u8> sha1(data: &[u8])`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L76)
- [`func String ws_guid()`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L157)
- [`func String accept_key(key: &str)`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L163)
- [`func Vec<u8> nonce16()`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L171)
- [`func Vec<u8> encode_text_frame(payload: &[u8], mask: &[u8])`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L194)
- [`func String parse_text_frame(buf: &[u8])`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L220)
- [`func String request(url: &str, message: &str)`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L277)
- [`func bool send(url: &str, message: &str)`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L376)

## json

Use decode + lookup para consultar por JSON Pointer. Ok(None) é caminho ausente, não null. Os auxiliares antigos de strings e caminhos com ponto tratam erros de outra forma. As rotas verificadas e JIT não herdam todas as operações da VM comum.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/stdlib-data-io.md)

- [`func JsonValue parse(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L12)
- [`func String stringify(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L16)
- [`func String stringify_pretty(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L20)
- [`func JsonValue object()`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L24)
- [`func JsonValue array()`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L28)
- [`func JsonValue null()`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L32)
- [`func JsonValue from_int(n: int)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L36)
- [`func JsonValue from_float(n: f64)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L40)
- [`func JsonValue from_bool(b: bool)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L44)
- [`func JsonValue from_str(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L48)
- [`func JsonValue at(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L53)
- [`func String at_str(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L64)
- [`func i64 at_int(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L72)
- [`func f64 at_float(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L80)
- [`func bool at_bool(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L88)
- [`func bool has_path(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L97)
- [`func i64 len_at(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L109)
- [`func Vec<String> keys_of(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L117)
- [`func bool is_object(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L124)
- [`func bool is_array(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L128)
- [`func bool is_null(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L132)
- [`func Option<String> locate(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L138)
- [`func bool is_valid(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L148)
- [`func String get(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L152)
- [`func i64 get_int(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L156)
- [`func f64 get_float(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L160)
- [`func bool get_bool(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L164)
- [`func bool has(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L168)
- [`func i64 len(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L172)
- [`func String pretty(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L176)
- [`func String minify(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L183)
- [`func Vec<String> keys(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L190)
- Rust: [`pub fn decode(text: &str) -> Result<JsonDocument, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L19)
- Rust: [`pub fn lookup(doc: &JsonDocument, pointer: &str) -> Result<Option<JsonDocument>, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L31)
- Rust: [`pub fn kind(doc: &JsonDocument) -> String`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L72)
- Rust: [`pub fn as_int(doc: &JsonDocument) -> Result<i64, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L85)
- Rust: [`pub fn as_float(doc: &JsonDocument) -> Result<f64, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L94)
- Rust: [`pub fn as_bool(doc: &JsonDocument) -> Result<bool, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L103)
- Rust: [`pub fn as_string(doc: &JsonDocument) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L107)
- Rust: [`pub fn object_keys(doc: &JsonDocument) -> Result<Vec<String>, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L114)
- Rust: [`pub fn array_len(doc: &JsonDocument) -> Result<i64, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L121)
- Rust: [`pub fn encode(doc: &JsonDocument) -> String`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L126)

## csv_text

Leia CSV em memória como linhas e campos, serialize a tabela ou normalize texto. Campos entre aspas não equivalem a dividir por vírgula. As interfaces de host e streaming têm contratos diferentes.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/stdlib-data-io.md)

- Rust: [`pub fn parse(text: &str) -> Result<Vec<Vec<String>>, String>`](https://github.com/liy77/mikasa/blob/main/std/csv_text.rs#L41)
- Rust: [`pub fn stringify(records: &[Vec<String>]) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/csv_text.rs#L104)
- Rust: [`pub fn normalize(text: &str) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/csv_text.rs#L148)

## db

Conectores SQLite e Postgres no Native AOT com serviços. Abra um handle, vincule parâmetros JSON, execute um comando e leia as linhas em JSON. O editor destaca SQL dentro de textos.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/mikasa-db.md)

- Mikasa: [`Db::open_sqlite`, `Db::open_postgres`, `Db::exec`, `Db::query_into`](https://github.com/liy77/mikasa/blob/main/std/native_db.mika)

## kv

Banco persistente local de chaves e valores UTF-8, sem SQL. get retorna None se a chave não existe. put_many reúne alterações em um snapshot. Funções antigas: Rust gerado e VM comum. AOT com serviços: importação separada da classe `KvStore`.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/mikasa-kv.md)

- Rust: [`pub fn get(path: &str, key: &str) -> Result<Option<String>, String>`](https://github.com/liy77/mikasa/blob/main/std/kv_store.rs#L244)
- Rust: [`pub fn put(path: &str, key: &str, value: &str) -> Result<Option<String>, String>`](https://github.com/liy77/mikasa/blob/main/std/kv_store.rs#L250)
- Rust: [`pub fn delete(path: &str, key: &str) -> Result<Option<String>, String>`](https://github.com/liy77/mikasa/blob/main/std/kv_store.rs#L265)
- Rust: [`pub fn compare_exchange( path: &str, key: &str, expected: &str, value: &str) -> Result<bool, String>`](https://github.com/liy77/mikasa/blob/main/std/kv_store.rs#L277)
- Rust: [`pub fn put_many(path: &str, entries: Vec<(String, String)>) -> Result<(), String>`](https://github.com/liy77/mikasa/blob/main/std/kv_store.rs#L300)

## text_data

Recorte por escalares Unicode, conversão de bytes UTF-8 e deduplicação estável. Índices de escalares não são offsets de bytes. Confira as limitações do perfil JIT ou AOT.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/text-data.md)

- Rust: [`pub fn scalar_count(input: &str) -> Result<i64, String>`](https://github.com/liy77/mikasa/blob/main/std/text_data.rs#L18)
- Rust: [`pub fn scalar_slice(input: &str, start: i64, end: i64) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/text_data.rs#L24)
- Rust: [`pub fn utf8_to_bytes(input: &str) -> Result<Vec<i64>, String>`](https://github.com/liy77/mikasa/blob/main/std/text_data.rs#L45)
- Rust: [`pub fn utf8_from_bytes(input: Vec<i64>) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/text_data.rs#L50)
- Rust: [`pub fn stable_unique_ints(mut input: Vec<i64>) -> Result<Vec<i64>, String>`](https://github.com/liy77/mikasa/blob/main/std/text_data.rs#L67)

## crypto

Codificação, resumos e autenticação de mensagens. As declarações não garantem um provedor em todos os backends.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/stdlib-data-io.md)

- [`func String base64_encode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L16)
- [`func u32 b64_value(c: u8)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L53)
- [`func String base64_decode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L73)
- [`func String hex_encode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L113)
- [`func String hex_decode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L126)
- [`func String sha256(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L150)
- [`func String sha512(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L160)
- [`func String hmac_sha256(key: &str, msg: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L171)
- [`func i64 crc32(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L188)

## pqc

Interfaces do provedor; consulte os tipos e perfis permitidos no guia. VM comum e Rust gerado são diferentes dos perfis com host e autorização explícita.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/pqc-quickstart.md)

- Rust: [`pub fn keygen() -> Result<PrivateKey, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L52)
- Rust: [`pub fn public_key(key: &PrivateKey) -> Result<PublicKey, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L58)
- Rust: [`pub fn export_public_key(key: &PublicKey) -> Result<Vec<i64>, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L65)
- Rust: [`pub fn import_public_key(wire: Vec<i64>) -> Result<PublicKey, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L72)
- Rust: [`pub fn encapsulate(key: &PublicKey) -> Result<(Vec<i64>, SharedSecret), String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L81)
- Rust: [`pub fn decapsulate(key: &PrivateKey, wire: Vec<i64>) -> Result<SharedSecret, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L90)
- Rust: [`pub fn derive_key_bytes(secret: &SharedSecret, context: &str) -> Result<Vec<i64>, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L100)

## reflect

Inspecione valores estruturados e campos nomeados. Métodos ficam identificados por tipo ou trait. Implementações repetidas do mesmo contrato não são métodos públicos distintos.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-safety.md)

- `Value`: [`func String show(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L50)
- `Reflected`: [`func Reflected new(type_name: &str, fields: Vec<(String, Value)>)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L71)
- `Reflected`: [`func String type_name(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L74)
- `Reflected`: [`func Vec<String> keys(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L77)
- `Reflected`: [`func Vec<Value> values(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L80)
- `Reflected`: [`func Vec<(String, Value)> fields(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L83)
- `Reflected`: [`func Option<Value> get(&self, name: &str)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L86)
- `Reflected`: [`func bool has(&self, name: &str)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L89)
- `Reflected`: [`func i64 len(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L92)
- `Reflected`: [`func bool is_empty(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L95)
- `Reflected`: [`func String show(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L99)
- `Reflect`: [`func Reflected reflect(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L109)
- `Reflect`: [`func Value to_value(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L110)
- [`func Reflected of<T: Reflect>(value: &T)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L156)

## zlib_bytes

API de vetores de bytes da VM e do Rust gerado. Defina um limite de descompressão; gzip e DEFLATE cru não são aceitos. O zlib nativo de Linux usa offsets de buffers.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-portable-zlib.md)

- Rust: [`pub fn zlib_compress_bytes(input: Vec<u8>) -> Result<Vec<u8>, String>`](https://github.com/liy77/mikasa/blob/main/std/zlib_bytes.rs#L27)
- Rust: [`pub fn zlib_decompress_bytes(input: Vec<u8>, max_output: i64) -> Result<Vec<u8>, String>`](https://github.com/liy77/mikasa/blob/main/std/zlib_bytes.rs#L34)

## portable_data

Imports nomeados compartilhados por Rust, VM, AOT e JIT habilitado. Operações limitadas em texto, CSV e caminhos relativos não dependem de sistema de arquivos.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/stdlib-data-io.md)

- [`func Result<int,int> portable_scalar_count(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L7)
- [`func Result<int,int> portable_csv_row_count(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L25)
- [`func Result<int,int> portable_relative_segments(path: &str, windows: bool)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L80)
- [`func Result<Vec<int>,int> portable_utf8_to_bytes(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L109)
- [`func Result<Vec<int>,int> portable_scalar_slice_bytes(text: &str, start: int, end: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L123)

- [`func Result<Vec<int>,int> portable_utf8_to_scalars(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L153)
- [`func Result<Vec<int>,int> portable_scalars_to_utf8(scalars: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L176)
- [`func Result<Vec<int>,int> portable_utf8_to_utf16(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L211)
- [`func Result<Vec<int>,int> portable_utf16_to_scalars(units: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L232)
- [`func Result<Vec<int>,int> portable_utf16_to_utf8(units: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L255)
- [`func Result<Vec<int>,int> portable_csv_column_counts(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L265)
- [`func Result<bool,int> portable_csv_is_rectangular(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L299)

## grep

VM comum, em fonte ou artefato. Seleção literal de linhas; pode ignorar maiúsculas ou inverter. Não usa regex.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-utilities.md)

- [`func Vec<String> grep(text: string, pattern: string)`](https://github.com/liy77/mikasa/blob/main/std/grep.mika#L20)
- [`func Vec<String> grep_select(text: string, pattern: string, ignore_case: bool, invert: bool)`](https://github.com/liy77/mikasa/blob/main/std/grep.mika#L24)

## awk

VM comum, em fonte ou artefato. Selecione uma coluna por registro. Zero devolve a linha inteira; campos ausentes viram strings vazias. Não interpreta programas awk.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-utilities.md)

- [`func string awk_field(record: string, field: int, separator: string)`](https://github.com/liy77/mikasa/blob/main/std/awk.mika#L25)
- [`func Vec<String> awk(text: string, field: int, separator: string)`](https://github.com/liy77/mikasa/blob/main/std/awk.mika#L29)

## fd

VM comum, em fonte ou artefato. Busque nomes de arquivos regulares por trecho literal; fd_all inclui nomes iniciados por ponto.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-utilities.md)

- [`func Vec<String> fd(root: string, pattern: string)`](https://github.com/liy77/mikasa/blob/main/std/fd.mika#L2)
- [`func Vec<String> fd_all(root: string, pattern: string)`](https://github.com/liy77/mikasa/blob/main/std/fd.mika#L6)

## du

VM comum, em fonte ou artefato. Some bytes lógicos de arquivos regulares, não blocos alocados em disco.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-utilities.md)

- [`func int du(root: string)`](https://github.com/liy77/mikasa/blob/main/std/du.mika#L3)

## jq

VM comum, em fonte ou artefato. Retorne fragmentos compactos para os seletores aceitos. jq_raw remove aspas das strings. O comando astra jq tem contrato próprio.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-utilities.md)

- [`func Vec<String> jq(doc: string, query: string)`](https://github.com/liy77/mikasa/blob/main/std/jq.mika#L92)
- [`func Vec<String> jq_raw(doc: string, query: string)`](https://github.com/liy77/mikasa/blob/main/std/jq.mika#L96)

## csv

Somente nativo direto Linux x86-64. Reescreva um fluxo CSV com limite explícito de tamanho.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-csv.md)

- [`func IO<IntRange<0,2>> csv_rewrite(maximum: IntRange<4,786432>, report: bool)`](https://github.com/liy77/mikasa/blob/main/std/native/csv.mika#L29)

## native_base64

Somente nativo direto Linux x86-64. Codifique ou decodifique da entrada padrão para a saída padrão.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/mikasa-native-base64.md)

- [`func base64_encode_stream()`](https://github.com/liy77/mikasa/blob/main/std/native/base64.mika#L6)
- [`func bool base64_decode_stream()`](https://github.com/liy77/mikasa/blob/main/std/native/base64.mika#L50)

## zlib

Somente nativo direto Linux x86-64. Passe offsets do banco de bytes e capacidade de saída, não ponteiros ou vetores.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-native-zlib.md)

- [`func int zlib_buffer_limit()`](https://github.com/liy77/mikasa/blob/main/std/native/zlib.mika#L18)
- [`func int zlib_decompress(src: int, len: int, dst: int, capacity: int)`](https://github.com/liy77/mikasa/blob/main/std/native/zlib.mika#L285)
- [`func int zlib_compress(src: int, len: int, dst: int, capacity: int)`](https://github.com/liy77/mikasa/blob/main/std/native/zlib.mika#L491)

## std/utf8.mika

Importação por arquivo. Valide limites de bytes antes de recortar ou interpretar UTF-8. Buffers mutáveis dependem do backend.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/portable-utf8-map.md)

- [`func bool utf8_boundary(s: &str, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L3)
- [`func int utf8_scalar_at(s: &str, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L12)
- [`func int utf8_find_from(s: &str, needle: &str, start: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L25)
- [`func Vec<int> utf8_copy_span(s: &str, start: int, end: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L41)
- [`func usize utf8_scalar_width(scalar: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L50)
- [`func bool utf8_can_push_scalar(bytes: &Vec<int>, scalar: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L59)
- [`func utf8_push_scalar(bytes: &mut Vec<int>, scalar: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L66)
- [`func int utf8_bytes_scalar_at(bytes: &Vec<int>, offset: usize)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L87)
- [`func int utf8_bytes_scalar_count(bytes: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L117)
- [`func int utf8_bytes_first_invalid(bytes: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L132)
- [`func bool utf8_can_append_bytes(bytes: &Vec<int>, incoming: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L149)
- [`func utf8_append_bytes(bytes: &mut Vec<int>, incoming: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L155)

## std/bounded_map.mika

Importação por arquivo: lista associativa ordenada por inserção. As operações fornecidas pelo compilador estão no guia, não neste arquivo.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/portable-utf8-map.md)

- [`type Map<K, V> = Vec<(K, V)>`](https://github.com/liy77/mikasa/blob/main/std/bounded_map.mika#L3)

## std/portable_csv_table.mika

Importação por arquivo. Tabelas e células são vetores de bytes. Use parse, edição e serialização com verificação de resultado. A lista inclui auxiliares do arquivo, não exports de um módulo nomeado.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/stdlib-data-io.md)

- [`func Result<Vec<int>,int> portable_csv_parse_table(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L7)
- [`func int portable_csv_validate_table(table: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L64)
- [`func int portable_csv_find_mark(table: &Vec<int>, row: int, column: int, start: bool)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L118)
- [`func Result<Vec<int>,int> portable_csv_table_cell(table: &Vec<int>, row: int, column: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L144)
- [`func int portable_csv_frame_len(table: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L160)
- [`func Result<Vec<int>,int> portable_csv_set_table_cell(table: &Vec<int>, row: int, column: int, replacement: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L166)
- [`func Result<Vec<int>,int> portable_csv_stringify_table(table: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L196)
- [`func Result<Vec<int>,int> portable_csv_single_cell_row(cell: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L238)
- [`func Result<Vec<int>,int> portable_csv_append_table_row(table: &Vec<int>, row: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L256)
- [`func Result<Vec<int>,int> portable_csv_remove_table_row(table: &Vec<int>, row: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L273)

## std/portable_json.mika

Importação por arquivo. Analisa átomos JSON limitados, não documentos aninhados arbitrários. A lista inclui auxiliares do arquivo.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/stdlib-data-io.md)

- [`func bool portable_json_space(byte: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L8)
- [`func int portable_json_start(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L12)
- [`func int portable_json_end(text: &str, start: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L19)
- [`func bool portable_json_keyword(text: &str, start: int, end: int, value: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L25)
- [`func Result<int,int> portable_json_integer_at(text: &str, start: int, end: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L37)
- [`func Result<int,int> portable_json_atom_kind(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L69)
- [`func Result<int,int> portable_json_integer(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L84)
- [`func Result<bool,int> portable_json_bool(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L92)

## std/portable_json_document.mika

Importação por arquivo. Use portable_json_locate para consultas limitadas por JSON Pointer. As etapas pj_doc_ são internas ao analisador.

[Guia e limitações](https://github.com/liy77/mikasa/blob/main/docs/pt-br/stdlib-data-io.md)

- [`func Result<Vec<int>,int> portable_json_locate(text: &str, pointer: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json_document.mika#L306)

## array

Operações verificadas de comprimento fixo em vetores portáteis, não arrays Rust const-generic. Repetição bool exige comprimento 0–65.536.

Construtores curtos: Array::repeat(value, length) e Array::repeat_bool(value, length) retornam vetores diretamente e exigem comprimento 0–65.536. Entrada inválida encerra a execução verificada; use array_repeat_int para Result recuperável.

- [`func Result<Vec<int>,int> array_repeat_int(value: int, length: int)`](https://github.com/liy77/mikasa/blob/main/std/array.mika#L4)
- [`func Result<Vec<int>,int> array_copy_exact_ints(values: &Vec<int>, length: int)`](https://github.com/liy77/mikasa/blob/main/std/array.mika#L12)
- [`func Result<Vec<int>,int> array_swap_ints(values: Vec<int>, a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/array.mika#L20)
- [`func Result<Vec<int>,int> array_replace_int(values: Vec<int>, index: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/array.mika#L29)
- [`func Vec<bool> array_repeat_bool(value: bool, length: int) requires { length >= 0 && length <= 65536 }`](https://github.com/liy77/mikasa/blob/main/std/array.mika#L39)

## vec

Transformações de vetores verificados e consultas bool/int por empréstimo. Limite de saída de 65.536 elementos.

Use IntVec::get_or(&values,index,fallback), first_or, last_or para leituras com valor alternativo explícito. BoolVec::get_or, any, all, count_true consultam bool. São métodos somente leitura e verificados; o valor alternativo é escolhido pelo chamador.

- [`func Result<int,int> vec_get_int(values: &Vec<int>, index: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L3)
- [`func Result<bool,int> vec_get_bool(values: &Vec<bool>, index: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L7)
- [`func Result<Vec<int>,int> vec_concat_ints(left: &Vec<int>, right: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L11)
- [`func Result<Vec<int>,int> vec_insert_int(values: &Vec<int>, index: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L21)
- [`func Result<Vec<int>,int> vec_remove_int(values: &Vec<int>, index: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L31)
- [`func Result<Vec<int>,int> vec_resize_ints(values: &Vec<int>, length: int, fill: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L42)
- [`func Result<Vec<int>,int> vec_take_ints(values: &Vec<int>, length: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L54)
- [`func Result<Vec<int>,int> vec_drop_ints(values: &Vec<int>, length: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L62)
- [`func int vec_count_true(values: &Vec<bool>)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L71)
- [`func bool vec_any_true(values: &Vec<bool>)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L80)
- [`func bool vec_all_true(values: &Vec<bool>)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L88)

## option

Resultados Option<int> reais. Use match exaustivo imediato; ADTs de entrada arbitrários e closures não são suportados no AOT verificado.

- [`func Option<int> option_int_if(condition: bool, value: int)`](https://github.com/liy77/mikasa/blob/main/std/option.mika#L4)
- [`func Option<int> option_nonzero_int(value: int)`](https://github.com/liy77/mikasa/blob/main/std/option.mika#L8)
- [`func Option<int> option_get_int(values: &Vec<int>, index: int)`](https://github.com/liy77/mikasa/blob/main/std/option.mika#L12)
- [`func Option<int> option_first_int(values: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/option.mika#L16)
- [`func Option<int> option_last_int(values: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/option.mika#L20)

## result

Construtores Result<int,int> e Result<bool,int> reais, preservando códigos de erro do chamador.

- [`func Result<int,int> result_int_if(condition: bool, value: int, error: int)`](https://github.com/liy77/mikasa/blob/main/std/result.mika#L4)
- [`func Result<bool,int> result_bool_if(condition: bool, value: bool, error: int)`](https://github.com/liy77/mikasa/blob/main/std/result.mika#L8)
- [`func Result<int,int> result_require_nonzero(value: int, error: int)`](https://github.com/liy77/mikasa/blob/main/std/result.mika#L12)
- [`func Result<int,int> result_require_range(value: int, lower: int, upper: int, error: int)`](https://github.com/liy77/mikasa/blob/main/std/result.mika#L16)

## default

Valores padrão explícitos para escalares e vetores vazios; não é o trait genérico Rust Default.

- [`func int default_int()`](https://github.com/liy77/mikasa/blob/main/std/default.mika#L2)
- [`func bool default_bool()`](https://github.com/liy77/mikasa/blob/main/std/default.mika#L3)
- [`func Vec<int> default_vec_int()`](https://github.com/liy77/mikasa/blob/main/std/default.mika#L4)
- [`func Vec<bool> default_vec_bool()`](https://github.com/liy77/mikasa/blob/main/std/default.mika#L8)

## ops

Divisão por piso, resto euclidiano, deslocamento à esquerda com verificação de overflow e deslocamento aritmético à direita.

- [`func Result<int,int> ops_floor_div(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/ops.mika#L3)
- [`func Result<int,int> ops_euclidean_rem(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/ops.mika#L11)
- [`func Result<int,int> ops_checked_shift_left(value: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/ops.mika#L21)
- [`func Result<int,int> ops_arithmetic_shift_right(value: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/ops.mika#L32)

## fmt

Formatação nativa de inteiros, floats binary64, alinhamento/truncamento por escalar Unicode, linhas de dados e diagnóstico escapado em vetores UTF-8 limitados. Opções avançadas retornam erros explícitos.

- [`func Result<Vec<int>,int> fmt_int_radix_bytes(value: int, radix: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L25)
- [`func Vec<int> fmt_int_bytes(value: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L29)
- [`func bool fmt_radix_valid(radix: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L30)
- [`func Vec<int> fmt_bool_bytes(value: bool)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L31)
- [`func Result<Vec<int>,int> fmt_int_options_bytes(value: int, radix: int, upper: bool, prefix: bool, sign: int, group: int, separator: int, min_digits: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L51)
- [`func Vec<int> fmt_hex_bytes(value: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L94)
- [`func Vec<int> fmt_binary_bytes(value: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L95)
- [`func Vec<int> fmt_octal_bytes(value: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L96)
- [`func Vec<int> fmt_grouped_bytes(value: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L97)
- [`func Result<Vec<int>,int> fmt_align_bytes(text: &str, width: int, fill: int, direction: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L126)
- [`func Result<Vec<int>,int> fmt_pad_left_bytes(text: &str, width: int, fill: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L152)
- [`func Result<Vec<int>,int> fmt_pad_right_bytes(text: &str, width: int, fill: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L153)
- [`func Result<Vec<int>,int> fmt_center_bytes(text: &str, width: int, fill: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L154)
- [`func Result<Vec<int>,int> fmt_truncate_bytes(text: &str, maximum: int, ellipsis: bool)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L158)
- [`func Result<Vec<int>,int> fmt_repeat_text_bytes(text: &str, count: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L187)
- [`func Result<Vec<int>,int> fmt_join_ints_bytes(values: Vec<int>, separator: &str)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L199)
- [`func Result<Vec<int>,int> fmt_table_row_bytes(values: &Vec<int>, widths: &Vec<int>, separator: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L220)
- [`func Result<Vec<int>,int> fmt_quote_bytes(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L246)
- [`func Result<Vec<int>,int> fmt_float_fixed_bytes(value: f64, precision: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L384)
- [`func Result<Vec<int>,int> fmt_float_scientific_bytes(value: f64, precision: int, upper: bool)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L388)
- [`class Fmt`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L423): `integer`, `boolean`, `hex`, `binary`, `octal`, `grouped`, `decimal`.

## primitive

Limites i64, sinal e operações bool; sem importar tipos primitivos Rust.

- [`func int int_min()`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L2)
- [`func int int_max()`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L3)
- [`func int int_bits()`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L4)
- [`func bool int_is_negative(value: int)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L5)
- [`func bool int_is_positive(value: int)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L6)
- [`func int int_signum(value: int)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L7)
- [`func bool int_is_even(value: int)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L12)
- [`func bool bool_not(value: bool)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L13)
- [`func bool bool_xor(a: bool, b: bool)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L14)

## error

Classificação de status e Result tipado; sem objetos genéricos Error.

- [`func bool error_is_status(status: int)`](https://github.com/liy77/mikasa/blob/main/std/error.mika#L3)
- [`func Result<int,int> error_from_status(status: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/error.mika#L4)
- [`func Result<bool,int> error_require(condition: bool, code: int)`](https://github.com/liy77/mikasa/blob/main/std/error.mika#L8)
- [`func int error_status_kind(status: int)`](https://github.com/liy77/mikasa/blob/main/std/error.mika#L12)

## panic

Encerramento fatal por precondição verificada, não unwind/catch Rust.

- [`func void panic_assert(condition: bool) requires { condition }`](https://github.com/liy77/mikasa/blob/main/std/panic.mika#L2)
- [`func void panic_now() requires { false }`](https://github.com/liy77/mikasa/blob/main/std/panic.mika#L5)

## mem

Aritmética verificada de offset/alinhamento lógico; não garante endereço nem tamanho ABI.

- [`func bool is_aligned_offset(offset: int, alignment: int)`](https://github.com/liy77/mikasa/blob/main/std/mem.mika#L12)
- [`func Result<int,int> padding_needed_for(offset: int, alignment: int)`](https://github.com/liy77/mikasa/blob/main/std/mem.mika#L18)
- [`func Result<int,int> align_up(offset: int, alignment: int)`](https://github.com/liy77/mikasa/blob/main/std/mem.mika#L26)
- [`func Result<int,int> array_layout_size(element_size: int, alignment: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/mem.mika#L38)
- [`func bool checked_range(length: int, offset: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/mem.mika#L53)

## alloc

Vetores de bytes próprios; sem handles brutos de alocador. Limites e status no guia de memória.

- [`func int alloc_byte_limit()`](https://github.com/liy77/mikasa/blob/main/std/alloc.mika#L3)
- [`func Result<Vec<int>,int> alloc_filled_bytes(size: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/alloc.mika#L5)
- [`func Result<Vec<int>,int> alloc_zeroed_bytes(size: int)`](https://github.com/liy77/mikasa/blob/main/std/alloc.mika#L17)
- [`func Result<Vec<int>,int> resize_bytes(data: &Vec<int>, size: int)`](https://github.com/liy77/mikasa/blob/main/std/alloc.mika#L30)

## ptr

Offsets limitados em vetor de bytes e leituras/escritas verificadas, não ponteiros brutos.

- [`func Result<int,int> read_byte(data: &Vec<int>, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L17)
- [`func Result<int,int> read_i64_le(data: &Vec<int>, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L23)
- [`func Result<Vec<int>,int> write_byte(data: &Vec<int>, offset: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L36)
- [`func Result<Vec<int>,int> write_i64_le(data: &Vec<int>, offset: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L50)
- [`func Result<Vec<int>,int> copy_within_bytes(data: &Vec<int>, source: int, target: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L71)
- [`func Result<Vec<int>,int> zero_range_bytes(data: &Vec<int>, offset: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L85)

## ascii

Classificação e conversão de caixa ASCII em inteiros.

- [`func bool is_ascii(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L2)
- [`func bool is_ascii_digit(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L3)
- [`func bool is_ascii_uppercase(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L4)
- [`func bool is_ascii_lowercase(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L5)
- [`func bool is_ascii_alphabetic(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L6)
- [`func bool is_ascii_alphanumeric(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L9)
- [`func bool is_ascii_hexdigit(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L12)
- [`func bool is_ascii_whitespace(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L15)
- [`func bool is_ascii_control(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L18)
- [`func bool is_ascii_graphic(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L21)
- [`func bool is_ascii_punctuation(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L22)
- [`func int to_ascii_uppercase(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L27)
- [`func int to_ascii_lowercase(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L31)

## char

Validação de escalar Unicode, comprimento UTF-8/UTF-16 e conversão de dígitos.

- [`func bool is_scalar(value: int)`](https://github.com/liy77/mikasa/blob/main/std/char.mika#L2)
- [`func Result<int,int> len_utf8(value: int)`](https://github.com/liy77/mikasa/blob/main/std/char.mika#L5)
- [`func Result<int,int> len_utf16(value: int)`](https://github.com/liy77/mikasa/blob/main/std/char.mika#L12)
- [`func Result<int,int> to_digit(value: int, radix: int)`](https://github.com/liy77/mikasa/blob/main/std/char.mika#L18)
- [`func Result<int,int> from_digit(digit: int, radix: int)`](https://github.com/liy77/mikasa/blob/main/std/char.mika#L27)

## str

Encontre a última ocorrência, inclusive com sobreposição. Retorna o deslocamento em bytes UTF-8, -1 se ausente e o comprimento em bytes se o padrão estiver vazio.

- [`func Result<int,int> find_last_text(text: &str, pattern: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L235)

A busca começa em um deslocamento de bytes UTF-8 e retorna a posição absoluta ou -1. O padrão vazio retorna o início informado. `Err(2)` indica início fora de 0 até o tamanho em bytes, inclusive.

- [`func Result<int,int> find_text(text: &str, pattern: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L119)
- [`func Result<int,int> find_text_from(text: &str, pattern: &str, start: int)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L124)

Operações UTF-8 limitadas de bytes/escalares e leitura decimal. @string é alias de @str, não String mutável Rust.

- [`func Result<int,int> byte_count(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L3)
- [`func Result<int,int> char_count(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L8)
- [`func Result<bool,int> is_ascii_text(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L18)
- [`func Result<bool,int> starts_with(text: &str, prefix: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L26)
- [`func Result<bool,int> ends_with(text: &str, suffix: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L36)
- [`func Result<int,int> find_byte(text: &str, byte: int)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L47)
- [`func Result<int,int> compare_bytes(left: &str, right: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L56)
- [`func Result<int,int> parse_int(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L74)

## hash

Adler-32 e DJB2 limitados, não hashes criptográficos.

- [`func Result<int,int> adler32(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/hash.mika#L3)
- [`func Result<int,int> djb2_32(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/hash.mika#L14)

## Escopo e validação

Este índice cobre funções e métodos públicos declarados pelos módulos distribuídos acima e as APIs indicadas para importação por arquivo. Não é um inventário de intrínsecos do compilador, primitivas exclusivas do despachante da VM, dependências Rust, métodos de GUI nem de cada perfil com host. Adaptadores internos, funções de teste e auxiliares privados do carregador não são imports públicos.

```sh
node scripts/stdlib-reference.mjs --check
```
