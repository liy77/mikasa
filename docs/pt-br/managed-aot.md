# Backend AOT gerenciado

[English](../en/managed-aot.md) · [Referência](../managed-aot.md).

`--backend managed` compila um programa Mikasa para código de máquina x86-64 com um runtime com coletor de lixo. Ele aceita classes, closures, coleções, `json`, threads e os módulos da biblioteca padrão. Por enquanto funciona no Windows x64.

```sh
mikasa run --backend managed app.mika -- first second
mikasa build --backend managed app.mika -o app.exe
mikasa build --backend managed --gui app.mika -o app.exe
mikasa test --backend managed app.mika
```

Defina `backend` como `managed` na seção `$runtime` do `properties.kson` para aplicar esse backend em `run` e `build`. `--gui` gera um executável que não abre console. A ferramenta `mikasa-managed` oferece os mesmos comandos: `run`, `test`, `build`, `build-gui` e `build-tests`.

## Valores

- Instâncias de classes e `Vec`s são referências compartilhadas. Alterar uma cópia tirada de um campo ou de um `Vec` altera o original. `clone()` cria uma cópia rasa.
- Strings são imutáveis. `find` e `slice` usam posições em bytes, e `find` retorna -1 quando não encontra nada.
- Closures como `|n| n * 2` capturam o contexto e podem ser passadas para `map`, `filter` e `sort_by`.
- Valores `json` são lidos com `valor["chave"]`.
- Funções livres desconhecidas são erros de compilação. Métodos de classes são resolvidos na execução, então um método com nome errado falha em tempo de execução.
- Os contratos `requires` e `ensures` são verificados em tempo de execução.

## Métodos embutidos

| Tipo | Métodos |
| --- | --- |
| string | `trim`, `trim_start`, `trim_end`, `find`, `slice`, `replace`, `lines`, `chars`, `contains`, `starts_with`, `ends_with`, `to_lowercase`, `to_uppercase`, `byte_at`, `byte_len` |
| Vec | `push`, `pop`, `insert`, `remove`, `clear`, `map`, `filter`, `sort_by`, `sorted`, `join` |
| Option, Result | `is_some`, `is_none`, `is_ok`, `is_err`, `unwrap`, `unwrap_or` |
| float | `abs`, `sqrt`, `round`, `floor`, `ceil`, `sin`, `cos`, `atan2` |

## Threads e callbacks

`spawn(worker)` e `spawn_with(entrada, worker)` de `@sync` iniciam uma thread, e `join(handle)` retorna o resultado. Chamadas a C pelo `@c` liberam o runtime, então as outras threads continuam durante chamadas nativas longas.

`callback(handler)` retorna o endereço de uma função C que chama `handler` com os seis primeiros argumentos inteiros e devolve o resultado `int`. Um programa pode criar no máximo 32 callbacks.

```mika
import { callback } from @sync

func int on_window(window: int, _b: int, _c: int, _d: int, _e: int, _f: int) { return 1 }

func main() {
    address = callback(on_window)
    println(address != 0)
}
```

## Buffers e memória nativa

`buffer.copy_to_address(address, index, count)` copia `count` bytes a partir de `index` no `Buffer` para um endereço nativo. `copy_from_address(address, index, count)` faz a cópia no sentido contrário. O endereço precisa apontar para pelo menos `count` bytes válidos.

`@c` também lê e escreve valores individuais na memória nativa: `load_u8`, `load_i8`, `load_u16`, `load_i16`, `load_u32`, `load_i32`, `load_i64`, `load_f32` e `load_f64`, com as funções `store_*` correspondentes. `load_f32(address)` lê em `address` e `load_f32(address, index)` lê o elemento `index`. `store_f32(address, value)` e `store_f32(address, index, value)` escrevem da mesma forma.

## Kernels

Uma função `#[kernel]` é compilada para código x86-64 sem boxing, para trabalho numérico como pixels e áudio. Parâmetros, variáveis locais e resultado são `int`, `float` ou `bool`. Ela aceita aritmética, operadores de bits, comparações, `if`, `while`, `loop`, `for` em intervalos, o operador ternário, `requires`, constantes do módulo, outros kernels e as funções `load_*` e `store_*` de `@c`. Funções comuns chamam kernels diretamente.

```mika
import { load_u8, store_u8 } from @c

#[kernel]
func void brighten(pixels: int, count: int, gain: float) {
    for i in 0..count {
        v = ((load_u8(pixels, i) as f64) * gain).round().clamp(0.0, 255.0) as int
        store_u8(pixels, i, v)
    }
}
```

Kernels aceitam `abs`, `sqrt`, `min`, `max`, `clamp`, `signum` em inteiros, e `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`, `ln`, `log2`, `log10`, `pow`, `hypot`, `floor`, `ceil`, `round`, `trunc` e `rem` em floats. Veja o [exemplo de kernel](../../examples/native/managed_kernel.mika).

## Janelas no mesmo processo

`UiHost`, de `@uikit`, controla um documento MocidaUI dentro do mesmo processo. Ele vem de um host ligado ao executável: um programa que embute `mikasa-managed` chama `register_ui_host` com uma `UiHostTable` antes de `mikasa_managed::cli()`. `UiHost::available()` informa se esse host está presente.

```mika
import { UiHost } from @uikit

func main() {
    window = UiHost::open("app.mui", false)
    if !window.valid() { println(window.error()); return }
    while window.next() {
        window.set_i32("count", window.get_i32("count") + 1)
    }
}
```

`next()` espera o próximo ciclo e retorna false quando a janela fecha. `get` e `set` tratam sinais de texto, `get_i32` e `set_i32` sinais inteiros, e `keep_animating()` pede outro ciclo. `UiHost::on_renderer(address, value)` executa o callback em `address` na thread do renderizador durante um ciclo. Os primeiros 4 ms de cada ciclo mantêm a trava do runtime, e callbacks vindos de código nativo a obtêm antes das threads em segundo plano.

`HostGlass`, de `@uikit`, pinta Liquid Glass sobre a área de trabalho em janelas transparentes. `follow(window, message)` acompanha o que está atrás de `window` e envia `message` quando muda, `stop()` encerra, `behind()` retorna 1 para fundo claro, 0 para escuro e -1 sem acompanhamento, e `auto_ink(mode)` escolhe a cor do texto. `compose`, `capture` e `shape` trabalham sobre memória nativa de pixels.

Veja o [exemplo executável](../../examples/native/managed.mika).

O Mikasa Native também executa esse exemplo, dentro dos limites em [cobertura AOT](aot-stdlib-coverage.md).
