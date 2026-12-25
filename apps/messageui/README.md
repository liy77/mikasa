# MessageUI

Mensageiro de mesa em Mikasa e MocidaUI. O host existente `astra-gui` abre a interface; a lógica fica em `backend.mika`.

## Rodar

Na raiz do repositório, com o host já compilado e as bibliotecas do mocida no caminho:

```sh
export MOCIDA_LIB_DIR=/caminho/para/mocida/build/linux/release-shared
export LD_LIBRARY_PATH="$MOCIDA_LIB_DIR"
ASTRA_MUI_PATH="$PWD/apps/messageui/messageui.mika" \
  ./astra-gui/target/debug/astra gui
```

`ASTRA_MUI_PATH` aponta para o documento da interface. O host carrega o `backend.mika` ao lado dele.

Captura sem foco:

```sh
ASTRA_MUI_PATH="$PWD/apps/messageui/messageui.mika" \
  ./astra-gui/target/debug/astra gui --shot /tmp/messageui.png --shot-frame 40
```

## Contas

- WhatsApp: o botão **WA** abre o login real por QR de aparelho conectado. A sessão só é marcada como conectada se o servidor aceitar o pareamento. Uma sessão válida é gravada em disco e, na próxima abertura, o app tenta retomá-la sem pedir outro QR. Se o servidor recusar, a tela mostra a falha.
- Telegram: o botão **TG** lê `TELEGRAM_API_ID` e `TELEGRAM_API_HASH` (ou `TG_API_ID` / `TG_API_HASH`). Se faltarem, a tela diz isso. Não coloque esses valores no repositório.
- Várias contas: cada botão no trilho troca a conta ativa, a lista, a conversa e o estado da conexão.

Sessões e QRs ficam em `~/.local/share/messageui`, ou em `MESSAGEUI_DATA` se essa variável existir. Esses arquivos não entram no git.

O envio de texto só acontece com sessão real. Se a conta não estiver conectada, a conversa diz que a mensagem não foi enviada.
