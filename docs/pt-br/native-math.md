# @math: núcleos numéricos nativos

[English](../en/native-math.md)

Importe funções por nome da biblioteca reservada `@math`. As funções escalares f64/f32 utilizam a matemática do host no runtime comum; os núcleos em lote processam um vetor ou uma matriz inteira por chamada ao gateway. A modalidade f32 armazena palavras binary32 reais, acumula em f64 e arredonda os resultados retornados ou os elementos gravados para f32. A ABI escalar existente do JIT amplia f32 internamente; essas conversões matemáticas de fronteira arredondam explicitamente para binary32.

## Geometria standalone para aplicações 3D

As classes de valor abaixo não requerem GPU, Buffer, broker matemático nem
transpilação Rust. Importe apenas esses nomes para gerar um executável x86-64
independente. As mesmas classes e algoritmos também são gerados em Rust; o compilador Rust fornece apenas as conversões exatas de bits. Misturar nomes com a matemática baseada em serviços mantém a
rota hosted.

```mika
import { Vec3F64, QuaternionF64, transform_point_f64 } from @math

func main() {
    point = Vec3F64::new(1.0, 2.0, 3.0)
    scale = Vec3F64::new(2.0, 2.0, 2.0)
    rotation = QuaternionF64::new(0.0, 0.0, 1.0, 0.0)
    origin = Vec3F64::new(10.0, 10.0, 10.0)
    result = transform_point_f64(point, scale, rotation, origin)
    println(result.valid() && result.x() == 8.0 && result.y() == 6.0 && result.z() == 16.0)
}
```

- **Vec3F64:** new(x,y,z), invalid(), valid(), x(), y(), z(), add, sub,
  scaled, hadamard, cross, dot, length, distance, normalized, reflected, lerp.
- **QuaternionF64:** new(x,y,z,w), invalid(), identity(), valid(), x(), y(), z(),
  w(), normalized, conjugate, multiply, rotate, from_axis_half_angle(axis,sine,cosine).
- **geometry_f64_from_bits(bits), geometry_f64_bits(value):** intercâmbio binary64 exato, incluindo sinal, subnormais e NaN.
- **transform_point_f64(point,scale,rotation,translation):** escala por componente,
  rotação e translação, nessa ordem, em coordenadas de mão direita com vetores coluna.

A multiplicação de quaternions é ordenada: q.multiply(r) aplica r antes de q
quando ambos são rotações unitárias. rotate normaliza seu quaternion antes de
rotacionar. from_axis_half_angle recebe seno e cosseno previamente calculados do
meio ângulo, não um ângulo em radianos; normaliza o par e o eixo.

Os componentes são palavras binary64 exatas em registros de valor fixos.
Não edite os campos internos; use os métodos. Construtores e operações que
retornam vetores rejeitam NaN/infinito e produzem valores inválidos diante de
resultados não finitos. A normalização rejeita comprimento zero, escala pelo
maior componente para evitar quadrados de magnitudes extremas e usa iteração
de Newton fixa na soma escalada. Valores inválidos têm componentes zero;
verifique valid() em vez de usar zero como sentinela. dot/length
retornam valores IEEE (NaN para entradas inválidas, infinito em overflow).
Distance retorna NaN se uma diferença de componentes for não finita.
Overflow intermediário em cross, reflect ou rotate extremo pode invalidar
um resultado matematicamente representável. Lerp aceita extrapolação finita.
Não há promessa de arredondamento exato da libm sqrt nem de matrizes/gráficos
arbitrários.

O [exemplo de conformidade de geometria](../../examples/native/math_geometry.mika)
cobre transformações, entradas inválidas/não finitas e limites extremos.
Execute com VM ou compile sem serviços:

```sh
mikasa vm run examples/native/math_geometry.mika
mikasa vm build examples/native/math_geometry.mika --native --target linux-x86_64 -o geometry
./geometry
```

Saída esperada: 23 linhas `true`. O mesmo arquivo pode ser executado com
`mikasa run --backend rust examples/native/math_geometry.mika`.

As classes `VectorF64`, `VectorF32`, `MatrixF64` e `MatrixF32` usam os mesmos cálculos sobre `Buffer` no Native, na VM, no JIT e no Rust gerado. Para testar, salve [o exemplo de vetores e matrizes](https://github.com/liy77/mikasa/blob/main/examples/native/math_classes.mika) como `main.mika` em um projeto. Cada comando imprime 11 linhas com `true`, incluindo a verificação da transformada de Fourier e de sua inversa.

```sh
mikasa run main.mika
astra run main.mika
mikasa jit main.mika
astra jit main.mika
mikasa run --backend rust main.mika
```

## Exemplo: vetores e matrizes sem offsets do banco

Use as classes nativas de vetor/matriz em vez de escolher offsets de armazenamento manualmente. Elas possuem armazenamento Buffer tipado gerenciado e expõem índices escalares e dimensões.

```mika
import { VectorF64, MatrixF64 } from @math

func main() {
    vector = VectorF64::alloc(2)
    vector.set(0,3.0)
    vector.set(1,4.0)
    println(vector.dot(vector) == 25.0)
    println(vector.norm() == 5.0)

    matrix = MatrixF64::alloc(2,2)
    matrix.set(0,0,1.0)
    matrix.set(1,1,2.0)
    result = matrix.multiply_vector(vector)
    println(result.get(0) == 3.0 && result.get(1) == 8.0)
    result.free()
    matrix.free()
    vector.free()
}
```

Arquivo executável: [math_vector_example.mika](../../examples/native/math_vector_example.mika). Três verificações imprimem `true`.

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

## Classes de vetores e matrizes (API de objetos recomendada)

```mika
import { VectorF64, MatrixF64 } from @math

func main() {
    vector = VectorF64::alloc(2)
    vector.set(0,3.0)
    vector.set(1,4.0)
    println(vector.dot(vector) == 25.0)

    matrix = MatrixF64::alloc(2,2)
    matrix.set(0,0,1.0)
    matrix.set(1,1,2.0)
    result = matrix.multiply_vector(vector)
    println(result.get(0) == 3.0 && result.get(1) == 8.0)
    result.free()
    matrix.free()
    vector.free()
}
```

As duas linhas imprimem true. Importe `VectorF64`, `VectorF32`, `MatrixF64` ou `MatrixF32` diretamente de `@math`. As classes utilizam o mesmo conjunto de Buffer gerenciado e os mesmos núcleos da API procedural, não um acelerador novo. Não há deslocamentos, ponteiros brutos, argumentos de descritor nem dimensões externas nas operações comuns de objetos.

Nas assinaturas seguintes, V representa VectorF64 ou VectorF32, M representa a classe MatrixF64 ou MatrixF32 correspondente, e F representa o escalar correspondente f64 ou f32.

| Construtor ou método de vetor | Assinatura / significado |
| --- | --- |
| V::alloc | (count: int) -> V; count elementos inicializados com zero |
| V::from_buffer | (data: Buffer) -> V; referência à mesma alocação ativa, alinhada à largura |
| V::copy_from | (data: Buffer) -> V; nova alocação e cópia de bytes |
| buffer | () -> Buffer; referência à mesma alocação ativa |
| copy | () -> V; alocação independente |
| length | () -> int; quantidade de elementos |
| get, set | (index: int) -> F; (index: int, value: F) -> void |
| sum, mean, variance, sample_variance, stddev, min, max, norm | () -> F |
| dot, distance, cosine_similarity, covariance | (other: V) -> F; comprimentos iguais |
| add, sub, mul, div | (other: V) -> V; elemento a elemento, saída nova |
| scale | (value: F) -> V; saída nova |
| normalize | () -> V; nova saída com norma unitária |
| fft | (inverse: int) -> V; amostras complexas intercaladas, 0 direta / 1 inversa |
| free | () -> void; libera a alocação gerenciada |

| Construtor ou método de matriz | Assinatura / significado |
| --- | --- |
| M::alloc | (rows: int, cols: int) -> M; matriz densa inicializada com zero |
| M::from_buffer, M::copy_from | (data: Buffer, rows: int, cols: int) -> M; referência à mesma alocação ou cópia independente |
| buffer, copy | () -> Buffer (referência à mesma alocação); () -> M (cópia independente) |
| rows, cols, length | () -> int; dimensões ou quantidade total de elementos |
| get, set | (row: int, col: int) -> F; (row: int, col: int, value: F) -> void |
| multiply | (other: M) -> M; colunas da esquerda iguais às linhas da direita |
| multiply_vector | (other: V) -> V; comprimento do vetor igual ao número de colunas |
| transpose | () -> M; troca as dimensões |
| add, sub | (other: M) -> M; exige dimensões idênticas |
| scale | (value: F) -> M |
| norm | () -> F; norma de Frobenius |
| free | () -> void; libera a alocação gerenciada |

Todos os índices começam em zero; matrizes são densas e organizadas por linhas. Cada método de matriz que lê dados valida dimensões positivas em relação à extensão exata de bytes da alocação ativa antes da indexação ou cálculo. Operações vetoriais validam o alinhamento de elementos e os comprimentos dos operandos. A FFT aceita o mesmo limite de amostras complexas em potência de dois da API procedural gerenciada. Não ocorre inferência automática de geometria nem conversão de precisão.

As regras de vida útil são explícitas: classes são registros escalares com identificadores. Passar ou atribuir um objeto copia o identificador, não os elementos. `from_buffer` e `buffer()` também referenciam a mesma alocação; mudanças feitas por uma referência aparecem em todos os objetos que referenciam a alocação, e `free()` invalida todas essas referências. Chame `copy()` ou `copy_from()` para obter uma alocação independente. Não libere referências à mesma alocação separadamente nem utilize qualquer referência após a liberação. Aritmética e transformações sempre criam novas alocações de saída e deixam as entradas intactas. Formas e identificadores podem ser verificados, mas o Buffer subjacente não possui etiqueta de precisão; não reinterprete uma alocação f64 ativa como f32. O conjunto gerenciado de 31 MiB é compartilhado entre alocações ativas e descritores temporários. Veja o [exemplo completo de classes](../../examples/native/math_classes.mika) e a API procedural abaixo.

## Buffers numéricos gerenciados (procedural)

```mika
import { alloc_f64, set_f64, dot_f64, norm_f64 } from @math

func main() {
    v = alloc_f64(2)
    set_f64(v,0,3.0)
    set_f64(v,1,4.0)
    println(dot_f64(v,v) == 25.0)
    println(norm_f64(v) == 5.0)
    v.free()
}
```

As duas linhas imprimem true. A API gerenciada elimina deslocamentos, descritores e capacidades de saída manuais; utiliza o conjunto compartilhado de `Buffer` e os mesmos núcleos numéricos. Cada função abaixo possui o sufixo `_f64` ou `_f32`, que identifica o formato dos elementos; nas assinaturas abaixo F representa essa precisão.

| Função | Assinatura gerenciada e retorno |
| --- | --- |
| alloc_F | (count: int) -> Buffer, count elementos zerados |
| length_F | (data: Buffer) -> int, número de elementos |
| get_F | (data: Buffer, index: int) -> F |
| set_F | (data: Buffer, index: int, value: F) -> void |
| sum_F, mean_F, variance_F, sample_variance_F, stddev_F, min_F, max_F, norm_F | (data: Buffer) -> F |
| dot_F, distance_F, cosine_similarity_F, covariance_F | (data: Buffer, other: Buffer) -> F |
| vector_add_F, vector_sub_F, vector_mul_F, vector_div_F | (data: Buffer, other: Buffer) -> Buffer |
| vector_scale_F | (data: Buffer, scale: F) -> Buffer |
| vector_normalize_F | (data: Buffer) -> Buffer |
| matmul_F | (left: Buffer, right: Buffer, rows: int, inner: int, cols: int) -> Buffer |
| transpose_F | (input: Buffer, rows: int, cols: int) -> Buffer |
| fft_F | (input: Buffer, inverse: int) -> Buffer |

Os índices começam em zero. Comprimentos contam elementos, não bytes. As entradas da multiplicação matricial devem conter exatamente rows × inner e inner × cols elementos; a saída contém rows × cols elementos. A entrada da transposição deve conter exatamente rows × cols. Para criar um sinal FFT complexo de N amostras, aloque 2 × N elementos e preencha posições alternadas real e imaginária; a saída tem o mesmo formato. Use inverse=0 para a transformada direta ou inverse=1 para a inversa. Os limites dimensionais e numéricos dos núcleos de baixo nível continuam valendo.

As transformações retornam buffers novos; as entradas permanecem intactas e o chamador possui a alocação retornada. Chame .free() em cada buffer que não for mais necessário; valores Buffer copiados referem-se à mesma alocação, e liberar uma cópia invalida todas as outras. O conjunto gerenciado possui 31 MiB no total entre buffers ativos e descritores temporários, não 31 MiB por resultado; a alocação pode falhar antes dos limites teóricos do banco de baixo nível.

Buffer armazena bytes e não carrega uma etiqueta de precisão. Use a mesma precisão da alocação e do preenchimento; uma visualização com precisão diferente não é detectada se a extensão em bytes for divisível pela nova largura. A biblioteca rejeita identificadores inválidos, comprimentos em bytes desalinhados, contagens/índices negativos ou excessivos, comprimentos vetoriais diferentes, formas matriciais incorretas e comprimentos FFT fora do limite de potência de dois. Falhas interrompem a execução em vez de retornar resultados numéricos parciais silenciosamente. Cada intervalo de entrada é autorizado pelo identificador gerenciado ativo antes de chamar o núcleo de baixo nível. A interface independe de deslocamentos brutos; não manipule a região gerenciada reservada por meio de chamadas ao banco de baixo nível enquanto mantiver alocações gerenciadas.

Para as quatro formas de execução (VM normal, VM com ownership, JIT e AOT native-services), veja o [exemplo gerenciado completo](../../examples/native/math_managed.mika).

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
