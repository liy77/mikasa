# SignalBridge nativo do UIKit (sinais tipados reais)

[English](../en/native-uikit-signal.md)

Native AOT hospedado, VM e Rust gerado acessam sinais inteiros reais de
um renderer desktop nativo Mocida compatível. A ponte usa IPC tipado,
não um ponteiro bruto de outro processo nem um valor de evento em cache.
Precise mantém sua API SignalBridge separada, vinculada ao Rust.

O código-fonte do host compatível está disponível como [patch reproduzível](../../scripts/mocida-signal-host-b83b1a7.patch) para o commit Mocida `b83b1a7ae4b973cfda47fc1c95d65b347896753b`. Ainda não está na main do Mocida nem em um renderer publicado. Em um checkout limpo correspondente, verifique e aplique com `git apply --check` e `git apply`. Siga as instruções de build da biblioteca nativa e compile o binário `mui-signal-host` com `--features standalone-native`. A aplicação do patch e a checagem de tipos Rust passaram; ainda falta executar a GUI desktop vinculada.

Compile o binário dedicado **mui-signal-host** do checkout Mocida
correspondente com a biblioteca desktop nativa (feature standalone-native).
Defina MUI_SIGNAL_HOST_BIN para esse executável confiável, ou coloque-o ao
lado do SDK/no PATH. Windows, GTK no Linux e AppKit no macOS precisam da
biblioteca nativa correspondente. mui-dev comum ou mui-native antigo não
substituem esse host. A janela negocia protocolo versão 1 e backend nativo
esperado após a montagem. Renderer ausente ou incompatível faz show()
falhar, sem fallback SDL. Janelas comuns sem sinais da ponte continuam
usando o renderer existente.

```mikasa
import { Window, SignalBridge, SignalRead } from @uikit

func main() {
    w = Window::new("Volume",400,300)
    w.signalSlider(1,0,100,25)
    w.signalInt(2,-2147483648)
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
| Window.signalInt(id, initial) | Declara sinal inteiro nativo real e texto atualizado |
| Window.signalSlider(id, min, max, initial) | Declara slider e texto atualizados pelo mesmo sinal |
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

## Sinais booleanos e strings

As APIs de janela também oferecem sinais booleanos como inteiros 0/1 e sinais UTF-8. O cliente de protocolo e a fixture de IPC dão suporte aos pedidos; o renderer desktop precisa implementar essas mensagens de string. A execução real da GUI com essa extensão ainda deve ser validada.

| API | Comportamento |
|---|---|
| Window.signalBool(id, initial) | Declara sinal booleano como 0/1. |
| Window.signalString(id, initial) | Declara sinal UTF-8, até 4096 bytes. |
| get_bool() / set_bool(value) | Leitura simplificada: false também representa falha. Use get_i32().ok() para distinguir. A escrita retorna status. |
| get_string_into(out: Buffer) | Retorna o número de bytes UTF-8 escritos ou status negativo; não presume terminador NUL. |
| set_string(value: &str) | Envia até 4096 bytes e retorna status da confirmação. |
