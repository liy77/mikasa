# SignalBridge nativo do UIKit (sinais tipados reais)

[English](../en/native-uikit-signal.md)

Use o `SignalBridge` normal do `@uikit` diretamente em **Native AOT**. A mesma API também está disponível na VM, no JIT opcional e no Rust gerado. Ela comunica sinais reais do renderer nativo Mocida por IPC tipado, sem ponteiros entre processos e sem valores simulados.

O host oficial `mui-signal-host` já está no [Mocida, revisão 2ef7eaa](https://github.com/liy77/mocida/tree/2ef7eaa46a1d6ccc4994e46832dd0e333f7c142c/mocida-rs/mui-dev). Para a garantia do limite de 4096 bytes e as validações adicionais, use o [patch complementar de protocolo](../../scripts/mocida-signal-host-2ef7eaa-bounds.patch) nessa revisão, com `git apply --check` e `git apply`. O parser do protocolo passou os testes e o código do host foi verificado pelo compilador; a GUI vinculada ainda requer teste real.

Compile o binário dedicado `mui-signal-host` com `--features standalone-native` seguindo as instruções da biblioteca nativa do Mocida. Defina `MUI_SIGNAL_HOST_BIN` para o executável confiável ou coloque-o no PATH. Execute o programa com `mikasa run main.mika` (Native AOT por padrão). Windows (Win32), Linux (GTK) e macOS (AppKit) precisam do renderer correspondente. A abertura valida a versão e as capacidades necessárias: renderer ausente ou incompatível falha explicitamente, sem SDL.

```mikasa
import { Window, SignalBridge, SignalRead } from @uikit

func main() {
    w = Window::new("Volume",400,300)
    w.signal_slider(1,0,100,25)
    w.signal_int(2,-2147483648)
    volume = SignalBridge::bind(w,1)
    if w.show() != 0 {
        w.close()
        return
    }
    reading = volume.get_i32()
    if reading.ok() {
        println(reading.value())
    }
    println(volume.set_i32(40))
    next = volume.get_i32()
    if next.ok() {
        println(next.value())
    }
    w.close()
}
```

| API | Comportamento |
|---|---|
| Window.signal_int(id, initial) | Declara sinal inteiro nativo real e texto atualizado |
| Window.signal_slider(id, min, max, initial) | Declara slider e texto atualizados pelo mesmo sinal |
| SignalBridge::bind(window, id) | Vincula um identificador à janela proprietária |
| get_i32() → SignalRead | Lê o estado real; confira ok()/status() antes de value() |
| set_i32(value) | Status 0 apenas após confirmação da atualização real |

IDs exclusivos de 1 a 256; inteiros com sinal i32; limites de slider de
−32.767 a 32.767 com min < max. Valor fora dos limites é rejeitado antes
de mudar o sinal. Antes de show(), após close(), ou com sinal desconhecido,
a ponte falha. Pedidos seriais e limitados; timeout ou resposta incorreta
invalida a conexão e encerra o renderer. SignalRead.value() só representa
valor real quando status() é 0. Captura não é suportada nas janelas de
sinais. A validação nativa pode rejeitar layouts e controles incompatíveis,
sem abrir outro backend.

O teste de protocolo valida IPC entre processos, mas não é um teste de
GUI; a compilação do renderer nativo correspondente e a interação com a
janela real precisam ser testadas separadamente.

## Booleanos, texto e sinais por nome

`SignalBridge::bind(w,id)` usa um ID numérico. Para carregar um arquivo MUI existente, `Window::open_mui("panel.mui")` e `SignalBridge::bind_named(w,"caption")` vinculam o nome diretamente. `NamedSignalBridge::bind(w,"caption")` é equivalente. Ambos têm as mesmas operações de leitura e escrita; o sinal precisa existir e ter o tipo correspondente.

| API | Comportamento |
|---|---|
| `signal_bool(id, initial)` | Declara booleano como 0/1. |
| `signal_string(id, initial)` | Declara texto UTF-8. |
| `get_bool()` / `set_bool(value)` | Leitura booleana e escrita confirmada. Para distinguir false de falha, use `get_i32().ok()`. |
| `get_string()` → SignalText | Resultado gerenciado: `ok()`, `status()` e `text()`. Libere com `close()`. |
| `set_string(value)` | Envia até 4096 bytes UTF-8, sem NUL. |
| `get_string_into(out)` | Alternativa com Buffer nos perfis Astra, retorna comprimento ou erro negativo. |

Para texto, não é necessário importar Buffer: `SignalText.text()` retorna a string; confira `ok()` (texto vazio também é válido) e libere o resultado com `close()`. O `NamedSignalBridge.close()` libera apenas o nome vinculado, não fecha a janela. Nomes de 1–64 bytes correspondem a identificadores ASCII: primeira letra ou `_`, depois letras, dígitos ou `_`.

Exemplo direto após abrir uma janela com sinal `caption`:

```mikasa
caption = SignalBridge::bind_named(w,"caption")
println(caption.set_string("Olá!"))
reading = caption.get_string()
if reading.ok() { println(reading.text()) }
reading.close()
caption.close()
```

[Fixture de sinais numerados](../../tests/fixtures/uikit_signal_portable.mika) · [Fixture de sinais nomeados](../../tests/fixtures/uikit_named_signal_portable.mika). A integração por IPC não equivale a validar pixels, interação física ou todos os renderers.
