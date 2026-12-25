# FFI escalar C confiável (@c)

[English](../en/native-c-ffi.md)

A biblioteca @c carrega uma biblioteca C compartilhada local pelo próprio sistema operacional, vincula assinaturas escalares C declaradas explicitamente e chama a função nativa real. Use exclusivamente **código nativo confiável** cuja ABI você conhece. Não é uma sandbox. O comando [mikasa c-lib](mikasa-c-interop.md) exporta funções Mikasa para um programa C; aqui é o caminho inverso.

## Chame uma função C

Para uma função C cuja assinatura é `int add(int a, int b)` (int C de 32 bits nos alvos suportados), declare a largura e a aridade corretas:

```mikasa
import { CLibrary } from @c

func main() {
    lib = CLibrary::openTrusted("/caminho/absoluto/biblioteca.so")
    add = lib.bindI32("add",2)
    println(add.call2(20,22))
    add.close()
    lib.close()
}
```

Use o caminho absoluto real de uma biblioteca compartilhada (`.dll` no Windows, `.so` no Linux ou `.dylib` no macOS). Carregar pode executar inicializadores nativos. O código C pode realizar qualquer operação que o processo hospedeiro permita; uma função pode travar, encerrar ou modificar o processo. Carregue somente bibliotecas que você compilou ou nas quais confia e use a ABI C exata. O símbolo exportado não contém uma assinatura C verificável; declarar incorretamente a assinatura pode causar comportamento indefinido.

## API

| Classe e método | Finalidade |
| --- | --- |
| CLibrary::openTrusted(path) | Abre um arquivo regular por caminho absoluto; dependências são resolvidas pelo SO. |
| library.bindI32(symbol, arity) | Vincula função C inteira com sinal de 32 bits (retorna CI32). |
| library.bindI64(symbol, arity) | Vincula função C inteira com sinal de 64 bits (retorna CI64). |
| library.bindF32(symbol, arity) | Vincula função C float (retorna CF32). |
| library.bindF64(symbol, arity) | Vincula função C double (retorna CF64). |
| function.call0() / call1(a) / call2(a,b) / call3(a,b,c) | Chama o número exato de parâmetros declarados, todos do mesmo tipo escalar do retorno. |
| function.close() | Invalida o vínculo, inclusive suas cópias. |
| library.close() | Invalida os vínculos da biblioteca antes de descarregar sua referência. |

Todo argumento e retorno deve ter o mesmo tipo escalar C e a aridade é de 0 a 3. CI32 e CI64 retornam int Mikasa; CI32 confere o intervalo antes de converter os argumentos. CF32 e CF64 usam f32 e f64. A API não passa endereços, ponteiros C, strings, structs, inteiros sem sinal, tipos misturados, símbolos C++ mangled, funções variádicas, callbacks ou retornos void. Para adaptar outra API, faça uma pequena função C intermediária confiável com a assinatura admitida. Nunca presuma a largura de `long`, pois ela varia entre plataformas; prefira inteiros C de largura fixa.

Limites por registro: 32 bibliotecas abertas e 256 vínculos; caminhos UTF-8 de até 4096 bytes, nomes de símbolos de até 255 letras/dígitos ASCII e underscores, sem busca por ordinal. IDs são monotônicos e não representam ponteiros. Fechar uma biblioteca invalida todos os seus vínculos, inclusive cópias. Caminhos, símbolos, aridade, intervalo e handles inválidos interrompem a execução com um diagnóstico. Bibliotecas distintas são independentes. O registro mantém o ponteiro tipado internamente após a vinculação, sem adivinhar funções ou assinaturas.

## Compile e execute o teste

O [exemplo em C](../../examples/native/c_ffi_fixture.c) exporta as 16 assinaturas suportadas. Em Linux:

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
