# Tipos ABI C e FFI escalar confiável (@c)

[English](../en/native-c-ffi.md)

A biblioteca @c carrega uma biblioteca C compartilhada local pelo próprio sistema operacional, vincula assinaturas escalares C declaradas explicitamente e chama a função nativa real. Use exclusivamente **código nativo confiável** cuja ABI você conhece. Não é uma sandbox. O comando [mikasa c-lib](mikasa-c-interop.md) exporta funções Mikasa para um programa C; aqui é o caminho inverso.

## Tipos da ABI C no Mikasa com backend Rust e Precise

Importe tipos C do alvo real sem supor que `char` tem sinal ou que `long`
sempre tem 64 bits:

```mikasa
import { c_void, c_char, c_int, c_long, c_uint, CStr, CString } from @c
```

O módulo Rust gerado exporta `c_void`, `c_char`, `c_schar`, `c_uchar`, `c_short`,
`c_ushort`, `c_int`, `c_uint`, `c_long`, `c_ulong`, `c_longlong`,
`c_ulonglong`, `c_float`, `c_double`, `CStr` e `CString`. São os tipos
reais de `std::ffi` do Rust, não handles inteiros. Em projetos com
`syntax = "precise"`, por exemplo:

```mikasa
import { c_void } from @c
extern "C" func *mut c_void identity(p: *mut c_void) { return p }
```

Um ponteiro `c_void` é um endereço opaco, não um inteiro Mikasa.
Desreferenciá-lo ou chamar funções estrangeiras inseguras exige respeitar
as invariantes de segurança do Rust. Precise usa Rust/Cargo; o backend Rust
gerado também fornece essas importações de tipos. Endereços brutos, callbacks,
tipos sem sinal e assinaturas misturadas arbitrárias **não** são expostos pelo broker
escalar Astra. Nas declarações `#[link]` hospedadas de VM/AOT, use diretamente
os aliases exatos `c_int` (i32), `c_longlong` (i64), `c_float` (f32) e
`c_double` (f64), sem importá-los, e os demais tipos de [qualquer assinatura C](#qualquer-assinatura-c).
As outras grafias de ABI são rejeitadas, não aproximadas. As funções Mikasa
geradas conservam os tipos de valores int/f32/f64 existentes. No [Precise](precise-stdlib.md), o compilador Rust resolve os nomes públicos de todo o módulo std::ffi; o broker escalar continua separado.

## Chame uma função C

Para uma função C cuja assinatura é `int add(int a, int b)` (int C de 32 bits nos alvos suportados), declare a largura e a aridade corretas:

```mikasa
import { CLibrary } from @c

func main() {
    lib = CLibrary::open_trusted("/absolute/path/to/library.so")
    add = lib.bind_i32("add",2)
    println(add.call2(20,22))
    add.close()
    lib.close()
}
```

Use o caminho absoluto real de uma biblioteca compartilhada (`.dll` no Windows, `.so` no Linux ou `.dylib` no macOS). Carregar pode executar inicializadores nativos. O código C pode realizar qualquer operação que o processo hospedeiro permita; uma função pode travar, encerrar ou modificar o processo. Carregue somente bibliotecas que você compilou ou nas quais confia e use a ABI C exata. O símbolo exportado não contém uma assinatura C verificável; declarar incorretamente a assinatura pode causar comportamento indefinido.

## API

| Classe e método | Finalidade |
| --- | --- |
| CLibrary::open_trusted(path) | Abre um arquivo regular por caminho absoluto; dependências são resolvidas pelo SO. |
| library.bind_i32(symbol, arity) | Vincula função C inteira com sinal de 32 bits (retorna CI32). |
| library.bind_i64(symbol, arity) | Vincula função C inteira com sinal de 64 bits (retorna CI64). |
| library.bind_f32(symbol, arity) | Vincula função C float (retorna CF32). |
| library.bind_f64(symbol, arity) | Vincula função C double (retorna CF64). |
| function.call0() / call1(a) / call2(a,b) / call3(a,b,c) | Chama o número exato de parâmetros declarados, todos do mesmo tipo escalar do retorno. |
| function.close() | Invalida o vínculo, inclusive suas cópias. |
| library.close() | Invalida os vínculos da biblioteca antes de descarregar sua referência. |

As quatro classes originais exigem o mesmo tipo escalar para cada argumento e retorno, com aridade de 0 a 3. CI32 e CI64 retornam int Mikasa; CI32 confere o intervalo antes de converter os argumentos. CF32 e CF64 usam f32 e f64. Para qualquer outra função, use [qualquer assinatura C](#qualquer-assinatura-c), abaixo.

Limites por registro: 32 bibliotecas abertas e 256 vínculos; caminhos UTF-8 de até 4096 bytes, nomes de símbolos de até 255 letras/dígitos ASCII e underscores, sem busca por ordinal. IDs são monotônicos e não representam ponteiros. Fechar uma biblioteca invalida todos os seus vínculos, inclusive cópias. Caminhos, símbolos, aridade, intervalo e handles inválidos interrompem a execução com um diagnóstico. Bibliotecas distintas são independentes. O registro mantém o ponteiro tipado internamente após a vinculação, sem adivinhar funções ou assinaturas.

### Assinaturas escalares adicionais

`lib.bind_void(symbol,0)` retorna CVoid para `void(void)`; com aridade 1 aceita `void(int32_t)`. Use `call0()` ou `call1(value)`, sem retorno. `lib.bind_f64_i32(symbol)` e `lib.bind_i32_f64(symbol)` vinculam `double(double,int32_t)` e `double(int32_t,double)`; ambos fornecem `call2`. As conversões i32 são verificadas antes da chamada. Consulte o [exemplo](../../examples/native/c_ffi_extended.mika).

## Qualquer assinatura C

`CLibrary::bind(symbol, signature)` aceita até 16 argumentos de tipos misturados na VM, VM checada, JIT, AOT com serviços e Rust gerado. Escreva o resultado e depois os argumentos: `"i32(ptr,u32,f64)"`. Os tipos são `void` (só como resultado), `bool`, de `i8`/`u8` a `i64`/`u64`, `isize`, `usize`, `char`, `long`, `ulong`, `f32`, `f64` e `ptr`. A largura de `long` e o sinal de `char` são os do sistema. Os inteiros têm o intervalo verificado antes da chamada; `u64` e ponteiros usam os 64 bits de um `int`.

Um bloco `#[link]` aceita os mesmos tipos com os nomes usuais, inclusive `*mut T`, `*const T` e os nomes `c_`, e gera as funções para você. Use `name` para uma biblioteca do sistema operacional: só as pastas do próprio sistema são consultadas. `extern "system"` é aceito nos sistemas de 64 bits suportados, onde equivale à ABI C.

```mikasa
import { CMemory } from @c

#[link(name = "user32")]
extern "system" {
    func isize GetForegroundWindow();
    func i32 GetWindowTextW(window: isize, text: *mut u16, size: i32);
}

func main() {
    title = CMemory::alloc(512)
    _size = GetWindowTextW(GetForegroundWindow(),title.address(),256)
    println(title.get_utf16(0,256))
    title.free()
}
```

| Classe | Uso |
| --- | --- |
| CFunction | `call0` a `call3`; com mais argumentos, envie os primeiros de três em três com `push(a,b,c)` e chame com os últimos. `CFunction::at(address,signature)` usa um ponteiro de função; `CFunction::method(object,index,signature)`, uma entrada de interface no estilo COM. |
| CBits | Números reais vão para uma CFunction como bits: `of_f32`, `of_f64`, `to_f32`, `to_f64`. O `#[link]` faz isso sozinho. |
| CMemory | `alloc(size)` cria memória zerada para structs e vetores, com checagem de limites. `trusted(address)` lê e escreve num endereço dado pelo código C, sem checagem. Os métodos `get_`/`set_` de cada tipo recebem deslocamentos em bytes; `set_text`, `get_text`, `set_utf16` e `get_utf16` tratam textos terminados em zero. |
| CCallback | Um ponteiro de função para o C. Guarda até quatro argumentos inteiros ou ponteiros de cada chamada, que o programa lê depois que a função C termina, e responde um valor escolhido antes: `returning(value)`, ou `returning_for(value,calls,after)` para encerrar uma enumeração. |

Passe structs por ponteiro e calcule os deslocamentos dos campos como o compilador C faz. Structs por valor, funções variádicas e callbacks que precisem executar código Mikasa antes de responder não são suportados. No AOT com serviços, a memória e os callbacks pertencem ao processo auxiliar, e cada acesso é uma chamada a ele. Veja o [exemplo completo](../../examples/native/c_abi.mika).

## Compile e execute o teste

O [exemplo em C](../../examples/native/c_ffi_fixture.c) exporta as 16 assinaturas homogêneas originais. Em Linux:

```sh
cc -shared -fPIC -O2 examples/native/c_ffi_fixture.c -o /tmp/libmikasa_c_fixture.so
```

No Windows compile uma DLL com compilador C compatível com a ABI MSVC; no macOS use `cc -dynamiclib`. Substitua o caminho absoluto de exemplo no [fonte Mikasa](../../examples/native/c_ffi.mika) e execute o mesmo código:

```sh
mikasa run --services examples/native/c_ffi.mika
mikasa run --backend vm examples/native/c_ffi.mika
mikasa run --backend rust examples/native/c_ffi.mika
```

A rota AOT com serviços executa código de máquina PE/ELF real, com um host que possui a biblioteca C. Escolha a ABI e caminho **do host**: se o host Windows intermediar um ELF no WSL, a biblioteca carregada continua sendo uma DLL Windows. O AOT independente não usa esse serviço. O interpretador, a VM com ownership, o JIT opcional e o Rust gerado compartilham o contrato do registro escalar. O módulo Rust gerado usa libloading 0.8.9; a execução comum do Astra não chama Cargo. Nunca execute código C desconhecido, em qualquer backend; o prazo do guest não é suficiente para parar código C arbitrário.

## Declarações de vínculo (#[link] dinâmico)

Para chamar várias vezes funções C, declare-as uma vez, sem abrir e vincular objetos manualmente. O mesmo fonte é convertido em chamadas ao registro C compartilhado pelos backends:

```mikasa
#[link(path = "/absolute/path/to/libmikasa_c_fixture.so", kind = "dylib")]
extern "C" {
    #[link_name = "mika_i32_2"]
    func i32 add(a: i32, b: i32);
    func i32 mika_state_step(value: i32);
}

func main() {
    println(add(20,22))
    println(mika_state_step(1))
    println(mika_state_step(1))
}
```

Com o exemplo C confiável, as três saídas são 42, 1 e 2. O runtime carrega a biblioteca na primeira chamada, mantém o símbolo tipado em cache e preserva a referência da biblioteca até o fim do registro. Assim variáveis globais C persistem entre as chamadas. `#[link_name = "export"]` é opcional; sem ele, o nome Mikasa é o nome exato da função C exportada. As declarações especificam i32, i64, f32 ou f64 e aridade de 0 a 3 parâmetros do mesmo tipo. As funções Mikasa geradas disponibilizam inteiros C das duas larguras como int (CI32 continua checando o intervalo) e preservam f32/f64. Cada função termina com ponto e vírgula, não com corpo Mikasa. Você também pode usar a grafia Rust `fn add(a: i32,b: i32) -> i32;` ou escrever `unsafe extern "C"` explicitamente.

Informe `path`, o caminho absoluto da biblioteca confiável, ou `name`, uma biblioteca do sistema operacional; `kind = "dylib"` é opcional. `kind = "static"` funciona apenas em [objetos arm64](native-cli.md#objetos-arm64-para-ios-macos-e-linux). Outras ABIs, funções variádicas e atributos desconhecidos são recusados. O atributo implementa **carregamento dinâmico**, não a diretiva Rust de vinculação estática em compilação. Astra AOT independente não chama linker externo; no nativo com serviços, a biblioteca C real é chamada pelo host.
Em hosts nativos suportados, use `mikasa run --services ARQUIVO.mika`; escolha `--backend vm` ou `--backend rust` para os outros caminhos. O [exemplo completo de vínculo](../../examples/native/c_link.mika) verifica os quatro tipos e várias chamadas que preservam estado C. Para gerenciar o registro diretamente, `CLibrary::open_linked(path)` e `bind_linked_i32/I64/F32/F64(symbol,arity)` expõem os mesmos handles dinâmicos em cache. Fechar um desses handles o invalida; chamadas posteriores reabrem/revinculam se necessário. Para controlar a vida útil de cada objeto independentemente, utilize `open_trusted` e `bind_i32/I64/F32/F64` comuns.

Os tipos declarados são uma promessa sobre a **ABI C real**. Os símbolos não permitem verificar essa promessa. Nunca carregue bibliotecas não confiáveis nem teste assinaturas por tentativa e erro.
