# @gpu: seleção e cálculo em GPU nativa

[English](../en/native_services_gpu.md)

`@gpu` expõe enumeração real e limitada de GPUs, filas do dispositivo selecionado, buffers e núcleos computacionais fixos por meio do runtime de serviços nativos do Astra. Utiliza wgpu 0.19.4 com implementações nativas DX12/Vulkan/Metal e WGSL validado. Não substitui a GPU por matemática em CPU, não modifica drivers nem altera configurações de energia ou de vídeo do sistema.

## Escolha do adaptador

| Seletor de backend / metadados | Valor |
| --- | --- |
| Seletor padrão | 0: DX12 no Windows, Vulkan no Linux, Metal no macOS |
| Backend explícito | 1 DX12 (Windows), 2 Vulkan (Windows/Linux), 3 Metal (macOS) |
| Tipo de dispositivo | 1 integrado, 2 dedicado, 3 GPU virtual |

Enumere com `gpu_refresh(backend)` ou `GpuAdapter::refresh(backend)`; 0 escolhe a política nativa da plataforma, não um fallback por software. O número retornado pode ser zero quando não há hardware suportado exposto. Adaptadores CPU/desconhecidos e nomes de renderizadores por software conhecidos (WARP, llvmpipe, lavapipe, SwiftShader, Microsoft Basic Render) são excluídos. GPUs virtuais são identificadas explicitamente; o runtime não consegue inferir a máquina física por trás de uma GPU virtual. Índices de adaptador começam em zero e são estáveis apenas até a próxima enumeração. A atualização falha enquanto há dispositivos ou buffers GPU abertos. A ordenação prioriza GPUs dedicadas, depois integradas e virtuais, e considera fabricante/dispositivo/nome. Selecione um índice após consultar seu nome, IDs numéricos de fabricante/dispositivo, backend e tipo; nenhuma GPU padrão global do processo ou configuração do sistema operacional é modificada. A enumeração identifica entradas do backend, não números de série físicos: duas entradas podem apresentar o mesmo nome e IDs (por exemplo, o mesmo adaptador exposto mais de uma vez pelo driver ou duas placas idênticas). Elas permanecem selecionáveis por índice; a contagem não é uma contagem deduplicada de placas físicas.

`gpu_count()` enumera o backend padrão sob demanda. Os limites do adaptador descrevem capacidades do driver, não VRAM livre nem uma garantia de que o serviço exponha todos os recursos. A descrição do driver pode estar vazia se o backend não a fornecer.

## Classes gerenciadas (recomendado)

- **GpuAdapter**: estáticos `refresh(backend:int)->int`, `count()->int`, `at(index:int)->GpuAdapter`. Métodos `valid()->bool`, `name(output:Buffer)->int`, `driver(output:Buffer)->int`, `vendor()->int`, `device_id()->int`, `backend()->int`, `kind()->int`, `max_buffer_bytes()->int`, `max_storage_binding_bytes()->int`, `max_workgroups()->int`, `max_invocations()->int`, `open()->GpuDevice`. Nome/driver grava bytes UTF-8 em um Buffer alocado pelo usuário e retorna a quantidade de bytes (sem terminador).
- **GpuDevice**: estático `open(index:int)->GpuDevice` ou abertura pelo adaptador; `status()->int`, `valid()->bool`, `adapter()->GpuAdapter`, `alloc(bytes:int)->GpuBuffer`, `wait(timeout_ms:int)->int`, `close()->int`. O contexto pertence ao adaptador escolhido. Verifique status/valid antes de alocar.
- **GpuBuffer**: `status()->int`, `valid()->bool`, `length()->int` em bytes, `upload(data:Buffer,offset:int)->int`, `download(output:Buffer,offset:int)->int`, `copy_to(target:GpuBuffer,bytes:int)->int`, `add_f32`, `mul_f32`, `sub_f32`, `div_f32` todos com `(other:GpuBuffer,output:GpuBuffer,count:int)->int`, `matmul_f32(other:GpuBuffer,output:GpuBuffer,rows:int,inner:int,cols:int)->int`, `free()->int`. Comprimentos dos Buffers do host de entrada/saída são os comprimentos da transferência. Alocações GPU são memória separada do dispositivo, não referências à memória de Buffer do host.

As funções práticas `gpu_name_into(index:int,output:Buffer)`, `gpu_driver_into(index:int,output:Buffer)`, `gpu_upload_from(handle:int,gpu_offset:int,data:Buffer)`, `gpu_download_into(handle:int,gpu_offset:int,output:Buffer)` e `gpu_matmul_buffers(left:int,right:int,output:int,rows:int,inner:int,cols:int)` retornam os mesmos status/tamanhos inteiros sem construir classes. Use o [guia de Buffer](native_services_buffer.md) para alocações do host e o [guia de matemática](native-math.md) para criar dados f32 no host.

GpuDevice e GpuBuffer guardam identificadores locais à execução. Atribuir uma classe copia o ID, não o recurso GPU. Free/close invalida todas as referências; libere buffers GPU antes de fechar o dispositivo. Identificadores nunca são reutilizados dentro de uma execução. Status negativos de construtores permanecem no objeto; não continue se `valid()` retornar falso.

```mika
import { GpuAdapter, GpuDevice, GpuBuffer } from @gpu
import { alloc_f32, set_f32, get_f32 } from @math

func main() {
    count = GpuAdapter::refresh(0)
    if count <= 0 {
        println("GPU unavailable")
        return
    }
    adapter = GpuAdapter::at(0)
    device = adapter.open()
    if !device.valid() { println(device.status()); return }
    a = device.alloc(4)
    b = device.alloc(4)
    result = device.alloc(4)
    if !(a.valid() && b.valid() && result.valid()) {
        println("GPU allocation failed")
        if a.valid() { a.free() }
        if b.valid() { b.free() }
        if result.valid() { result.free() }
        device.close()
        return
    }
    x = alloc_f32(1)
    y = alloc_f32(1)
    z = alloc_f32(1)
    p: f32 = 3.0
    q: f32 = 4.0
    expected: f32 = 7.0
    set_f32(x,0,p)
    set_f32(y,0,q)
    if a.upload(x,0) == 4 && b.upload(y,0) == 4 {
        if a.add_f32(b,result,1) == 1 {
            if result.download(z,0) == 4 { println(get_f32(z,0) == expected) }
        }
    }
    a.free()
    b.free()
    result.free()
    device.close()
    x.free()
    y.free()
    z.free()
}
```

Saída esperada com hardware: true. Em uma máquina sem GPU suportada o exemplo imprime GPU unavailable e não executa cálculo. O [exemplo completo de integração de GPU](../../examples/native/gpu.mika) também verifica multiplicação matricial real, rejeita referências perigosas e verifica a liberação explícita.

## ABI de baixo nível (avançado)

Todos os argumentos e retornos são int com sinal, exceto objetos gerenciados. Deslocamentos e tamanhos na memória do host são intervalos explícitos de bytes no banco compartilhado, na área direta ou no pool gerenciado ativo.

| Op | Função (todas retornam int) | Sucesso |
| --- | --- | --- |
| 920 | `gpu_refresh(backend: int)` | número de adaptadores físicos/virtualizados |
| 921 | `gpu_count()` | número atual de adaptadores |
| 922 | `gpu_name(index: int, output: int, capacity: int)` | bytes UTF-8 |
| 923 | `gpu_vendor(index: int), gpu_device_id(index: int), gpu_backend(index: int), gpu_type(index: int)` | metadados numéricos |
| 923 | `gpu_max_buffer(index: int), gpu_max_binding(index: int), gpu_max_workgroups(index: int), gpu_max_invocations(index: int)` | limites de capacidade do adaptador |
| 924 | `gpu_open(index: int)` | identificador positivo de dispositivo |
| 925 | `gpu_close(device: int)` | 0 |
| 926 | `gpu_alloc(device: int, bytes: int)` | identificador positivo de buffer GPU |
| 927 | `gpu_upload(buffer: int, gpu_offset: int, data: int, length: int)` | bytes enfileirados |
| 928 | `gpu_download(buffer: int, gpu_offset: int, output: int, capacity: int)` | bytes copiados |
| 929 | `gpu_free(buffer: int)` | 0 |
| 930–933 | `gpu_add_f32(left: int, right: int, output: int, count: int), gpu_mul_f32(left: int, right: int, output: int, count: int), gpu_sub_f32(left: int, right: int, output: int, count: int), gpu_div_f32(left: int, right: int, output: int, count: int)` | elementos enfileirados |
| 934 | `gpu_copy(source: int, target: int, bytes: int)` | bytes enfileirados |
| 935 | `gpu_wait(device: int, timeout_ms: int)` | 0 após conclusão |
| 936 | `gpu_size(buffer: int)` | tamanho do buffer em bytes |
| 937 | `gpu_adapter_index(device: int)` | índice do adaptador |
| 938 | `gpu_matmul_f32(descriptor: int, length: int)` | elementos de resultado enfileirados |
| 939 | `gpu_driver(index: int, output: int, capacity: int)` | bytes de informações do driver |

O descritor 938 possui exatamente 48 bytes, contendo seis valores i64 little-endian: identificador do buffer GPU esquerdo, identificador do buffer GPU direito, identificador do buffer GPU de saída, rows, inner, cols. São matrizes densas de f32 em ordem de linhas. Dimensões são positivas, extensão esquerda rows×inner e direita inner×cols, saída rows×cols. Não há transposição nem preenchimento implícitos. Produtos são limitados a 16.777.216 iterações de multiplicação e soma por submissão matricial. Todos os buffers devem pertencer ao mesmo dispositivo. A saída deve ser distinta das duas entradas; as duas entradas somente leitura podem referenciar o mesmo buffer. A mesma regra vale para operações elemento a elemento. O prefixo necessário completo de cada buffer GPU é verificado antes do despacho.

Transferências de buffers GPU exigem deslocamentos GPU e comprimentos divisíveis por quatro. Deslocamentos de bytes do host não precisam estar alinhados. A cópia opera sobre prefixos começando em zero; copiar um buffer nele mesmo é uma operação vazia validada. Buffers são inicializados com zero segundo a semântica de segurança WebGPU. O cálculo consome/produz valores IEEE f32 reais na GPU; aplica-se o arredondamento usual da GPU, não aritmética real exata.

Upload/cópia/cálculo retornam uma contagem após submissão à fila. A leitura bem-sucedida espera a conclusão na GPU e só copia bytes ao banco do host quando o mapeamento é bem-sucedido. `gpu_wait` espera operações submetidas por 1 a 10.000 ms. Em caso de timeout, não interprete saída inacabada como resultado; o driver ainda pode estar processando operações enfileiradas. Não há garantia de tempo real nem cancelamento para execução GPU, criação de shader e chamadas ao driver. O tempo limite do lançador de serviços nativos permanece aplicável separadamente. Há no máximo 32 submissões pendentes contabilizadas por dispositivo; ao atingir o limite, a próxima submissão espera a fila por até 10 s. A liberação de um buffer aguarda operações pendentes antes de devolver capacidade à conta do serviço; um timeout mantém o buffer ativo, para tentativa posterior.

## Erros e limites de recursos

| Retorno | Significado |
| --- | --- |
| positivo | identificador válido, contagem ou metadados do dispositivo |
| 0 | operação vazia bem-sucedida, índice/metadado zero ou nenhum adaptador disponível (contagem) |
| -1 | argumentos inválidos, alinhamento, dimensões, campos reservados ou risco de referência sobreposta |
| -2 | índice de adaptador inexistente |
| -3 | backend não suportado nesse host ou adaptador sem capacidades mínimas de cálculo |
| -5 | falha do driver/dispositivo, dispositivo perdido, falha de validação GPU ou alocação |
| -6 | capacidade de destino insuficiente para texto do adaptador |
| -7 | identificador inválido/liberado ou buffers de dispositivos diferentes |
| -8 | limite de recursos ativos/trabalho, atualização enquanto ativo ou fechamento com buffers GPU ativos |
| -9 | timeout de leitura ou espera explícita |
| erro de execução | intervalo físico inválido no banco do host ou descritor matricial malformado |

Até 64 adaptadores enumerados, 8 dispositivos abertos, 128 buffers ativos, 16 MiB por buffer, 64 MiB de capacidade total solicitada em buffers GPU. Transferências do banco do host devem caber em intervalos ativos verificados; o conjunto gerenciado de Buffer tem 31 MiB compartilhados. Alocações adicionais do driver e uso de recursos não são apresentados como medidas exatas de VRAM. Não há compilação WGSL arbitrária, endereços de memória, superfícies de renderização, janelas, apresentação gráfica, ray tracing, controle do driver gráfico nem fallback CPU. O acesso ao serviço GPU possui efeitos de host e está indisponível em Pure e execuções protegidas.

## Backends e verificação

O mesmo runtime nativo é utilizado pela VM Astra, VM com ownership, JIT Cranelift e PE/ELF nativo com intermediário via `astra native-services`. A GPU está no host que executa o intermediário; o convidado ELF Windows `--wsl` usa a GPU do host Windows, não a enumeração do convidado WSL. O runtime Linux em hardware nativo seleciona Vulkan; o runtime macOS seleciona Metal onde compilado e suportado (PE/ELF nativo apenas Windows/Linux). Um runtime Linux executado diretamente no WSL rejeita a GPU com -3 antes de abrir Vulkan: a implementação de tradução dzn não é estável neste ambiente, e não é usada como substituto de GPU. Para um convidado ELF no WSL, use o intermediário Windows via native-services --wsl para acessar DX12 real. A disponibilidade depende do suporte real do driver, e nenhum renderizador por software é substituído.

O runtime nativo Rust para Windows foi testado em uma NVIDIA GeForce RTX 3060 real via DX12 e via Vulkan selecionado explicitamente no Windows: soma/multiplicação/subtração/divisão binárias f32 e multiplicação matricial 2×2 em ordem de linhas retornaram valores conhecidos na leitura GPU. Nenhum núcleo numérico CPU foi utilizado. O hardware Linux/macOS depende do host de execução; a ausência de adaptador é informada, não tratada como sucesso de execução GPU. Veja [serviços nativos compartilhados](native-services.md).
