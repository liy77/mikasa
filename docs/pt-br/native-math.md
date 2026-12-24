# @math: núcleos numéricos nativos

[English](../en/native-math.md)

Importe funções por nome da biblioteca reservada `@math`. O cálculo é nativo do Astra, sem transpilação para Rust. As funções escalares f64/f32 utilizam a matemática do host no runtime comum; os núcleos em lote processam um vetor ou uma matriz inteira por chamada ao gateway. A modalidade f32 armazena palavras binary32 reais, acumula em f64 e arredonda os resultados retornados ou os elementos gravados para f32. A ABI escalar existente do JIT amplia f32 internamente; essas conversões matemáticas de fronteira arredondam explicitamente para binary32.

## Exemplo

```mika
import { math_write, math_dot, math_norm, math_sqrt } from @math

func main() {
    math_write(0,3.0)
    math_write(8,4.0)
    println(math_dot(0,2,0) == 25.0)
    println(math_norm(0,2) == math_sqrt(25.0))
}
```

As duas linhas são true. O [exemplo nativo completo](../../examples/native/math.mika) cobre escalares, zero com sinal, estatística, matrizes, FFT e binary32.

Execute com `astra run ARQUIVO.mika`, `astra run --owned ARQUIVO.mika`, `astra jit ARQUIVO.mika` (recurso Cranelift) ou `astra native-services ARQUIVO.mika` (PE/ELF real com intermediário nativo). Chamadas em lote utilizam o [banco compartilhado de 1 MiB](native_services_buffer.md). O AOT dependente do serviço utiliza o intermediário e não é autônomo; não há retorno ao interpretador. O gateway geral de serviços possui efeitos sobre o host e não está disponível em execução Pure/protegida. Constantes, conversões de bits e aritmética comum não possuem efeito do gateway por si só.

## Funções escalares

Cada nome abaixo tem uma segunda forma que termina em `_f32`, com a mesma assinatura, substituindo f64 por f32. Os cálculos escalares seguem o comportamento de domínio IEEE (por exemplo, raiz quadrada de número negativo produz NaN, e estouro pode produzir infinito). Não use padrões de bits de float como códigos de retorno.

| Nomes das funções | Argumentos e retorno |
| --- | --- |
| math_pi, math_tau, math_e | () -> f64 |
| math_abs, math_sqrt, math_cbrt | (x: f64) -> f64 |
| math_sin, math_cos, math_tan, math_asin, math_acos, math_atan | (x: f64) -> f64, radianos |
| math_exp, math_exp2, math_ln, math_log2, math_log10 | (x: f64) -> f64 |
| math_floor, math_ceil, math_round, math_trunc | (x: f64) -> f64; round desempata afastando do zero |
| math_sinh, math_cosh, math_tanh, math_expm1, math_log1p | (x: f64) -> f64 |
| math_pow, math_atan2, math_hypot, math_log | (x: f64, y: f64) -> f64; atan2 recebe primeiro a coordenada y e depois x; log usa o segundo argumento como base |
| math_lerp | (a: f64, b: f64, t: f64) -> f64; permite extrapolação |

## Armazenamento tipado

| Nome | Assinatura |
| --- | --- |
| math_bits | (x: f64) -> int |
| math_from_bits | (bits: int) -> f64 |
| math_bits_f32 | (x: f32) -> int (palavra de 32 bits estendida com zero) |
| math_from_bits_f32 | (bits: int) -> f32 (utiliza os 32 bits inferiores) |
| math_write / math_write_f32 | (offset: int, x: f64 / f32) -> void |
| math_read / math_read_f32 | (offset: int) -> f64 / f32 |

São conversões que preservam bits, não conversões numéricas. O banco usa IEEE binary64 little-endian (8 bytes por valor) ou binary32 (4 bytes). Deslocamentos são em bytes, enquanto comprimentos abaixo contam elementos. Reserve regiões distintas de forma deliberada; nenhum ponteiro do programa é exposto. O zero com sinal é preservado. Não há garantia de fidelidade da carga útil de NaN binary32 ao atravessar a representação escalar ampliada da VM/JIT. Os intervalos de saída são verificados antes da escrita, e sobreposições entre entrada e saída são seguras para todos os núcleos em lote (as entradas são copiadas antes da saída).

## Reduções vetoriais

Todos os nomes a seguir têm formas `_f32`, que retornam f32 e leem entrada binary32. Vetores binários devem ter o mesmo comprimento. Os valores de entrada em lote devem ser finitos; intervalos ou domínios inválidos interrompem a execução.

| Nomes | Assinatura e definição |
| --- | --- |
| math_sum | (offset: int, length: int) -> f64; soma compensada |
| math_mean | (offset, length) -> f64; média aritmética |
| math_variance, math_sample_variance | (offset, length) -> f64; denominador populacional N ou amostral N-1 |
| math_stddev | (offset, length) -> f64; desvio padrão populacional |
| math_min, math_max | (offset, length) -> f64 |
| math_norm | (offset, length) -> f64; norma euclidiana L2 |
| math_dot | (offset, length, other: int) -> f64; produto escalar compensado |
| math_distance | (offset, length, other) -> f64; distância euclidiana |
| math_cosine_similarity | (offset, length, other) -> f64; exige normas não nulas |
| math_covariance | (offset, length, other) -> f64; covariância populacional |

Soma, produto escalar, norma e distância aceitam comprimento zero e retornam zero. Média, variância, desvio padrão, mínimo, máximo, covariância e similaridade de cosseno exigem ao menos um elemento; a variância amostral exige dois. A norma escalonada evita estouro desnecessário ao elevar números grandes ao quadrado; a soma compensada melhora o cancelamento, mas não é precisão arbitrária. Diferenças e produtos intermediários muito grandes ainda podem estourar.

## Transformações vetoriais

Construa um descritor de 32 bytes com `math_vector_descriptor(desc: int, left: int, right: int, output: int, length: int) -> void`. Contém quatro palavras i64 little-endian nos deslocamentos +0/+8/+16/+24. Para escala, use `math_scale_descriptor(desc: int, input: int, scale: f64, output: int, length: int) -> void` (ou math_scale_descriptor_f32 com escala f32), que codifica os bits da escala no campo right. Para normalização, use right igual a 0. As funções seguintes recebem (desc: int) -> int e retornam a quantidade de elementos gravados; cada nome tem uma versão `_f32` que utiliza binary32:

- math_vector_add, math_vector_sub, math_vector_mul, math_vector_div: elemento a elemento.
- math_vector_scale: multiplica cada elemento pelo escalar.
- math_vector_normalize: divide pela norma L2; vetor de norma zero interrompe a execução; a normalização escalonada também funciona quando a norma matemática excede o intervalo de f64.

As entradas devem ser finitas; operações IEEE, como divisão por zero, podem produzir saída não finita.

## Matrizes e FFT

`math_matrix_descriptor(desc: int, left: int, right: int, output: int, rows: int, inner: int, cols: int) -> void` grava seis palavras i64 (48 bytes). Matrizes são vetores densos em ordem de linhas. `math_matmul(desc: int) -> int` multiplica rows × inner por inner × cols e retorna rows × cols. A multiplicação matriz-vetor é a mesma operação com cols=1. Dimensões precisam ser positivas, os intervalos devem caber no banco e rows × inner × cols não pode exceder 16.777.216. O laço interno contíguo melhora a localidade e oferece oportunidades de vetorização pelo compilador, sem dependência de BLAS ou GPU.

`math_transpose(input: int, output: int, rows: int, cols: int) -> int` grava cols × rows em ordem de linhas e retorna a quantidade de elementos. `math_fft(input: int, output: int, length: int, inverse: int) -> int` calcula FFT complexa de radix-2 sobre palavras intercaladas [re0,im0,re1,im1,...]. O comprimento conta amostras complexas, deve ser uma potência de dois entre 1 e 32768; inverse=0 executa a transformada direta e inverse=1 a inversa com escala 1/N. Retorna a quantidade de amostras complexas gravadas. Essas funções têm equivalentes `_f32`. Não há preenchimento implícito.

## Falhas e desempenho

Deslocamentos, dimensões, tamanhos de descritores, aritmética de comprimento ou argumentos de domínio inválidos produzem erros/interrupções de execução, não códigos negativos nem escritas parciais. Erros de domínio escalar IEEE retornam valores IEEE. O banco e as alocações de trabalho limitadas restringem armazenamento; não há ABI geral Vec<f64>, garantia de SIMD, tipo complexo, BLAS de tamanho arbitrário, aceleração GPU ou execução paralela automática. Os núcleos em lote são O(N) nas operações vetoriais, O(rows × inner × cols) na multiplicação e O(N log N) na FFT. O desempenho JIT/AOT depende da CPU do host, perfil do compilador, tamanho dos dados e custo do gateway; chamadas escalares AOT podem ser dominadas pelo custo do intermediário. Prefira uma operação em lote em vez de chamadas escalares ao gateway em laços internos.

Medição local do núcleo otimizado com `rustc --edition=2021 -O scripts/native_math_benchmark.rs`: Ryzen 7 5700G, Windows, Rust 1.95.0, um thread; medianas após três aquecimentos: produto escalar de 65.536 elementos f64 0,902 ms (31 amostras), multiplicação 128 × 128 f64 0,679 ms (21) e FFT de 16.384 amostras complexas f64 0,710 ms (21). A medição inclui validação e movimentação de dados dentro do núcleo, mas não compilação do programa, VM, JIT ou transferência do intermediário AOT. É uma observação local, não uma garantia de desempenho.

Veja [serviços nativos](native-services.md) e [native_buffer](native_services_buffer.md).
