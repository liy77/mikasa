# Remote Control

App de acesso remoto para pastas + CLI no PC host (inspirado no UX de conexão do Parsec — **sem** screen sharing). UI em **Mikasa / MocidaUI**; daemon host em TypeScript.

## Layout

```
apps/remote-control/
├── ui/
│   ├── remote-control.mika   # janela + pareamento + painéis (pastas / terminal / agentes)
│   └── app.bundle
├── host/                     # daemon Node/TS (WebSocket + HTTP de apoio)
│   └── src/{index,session,folder,shell,agents,protocol}.ts
├── shared/
│   ├── shares.json           # ACL de pastas no host
│   └── agents.json           # comandos configuráveis por agente
├── scripts/
│   ├── run-host.ps1
│   ├── run-ui.ps1
│   └── smoke-host.ps1
└── README.md
```

Não faz parte do Cargo workspace do mikasa (igual `installer-gui` / `astra-gui`).

## Pré-requisitos (Windows)

1. **Node.js ≥ 20** (`node` / `npm` no PATH)
2. **Mikasa toolchain** (`mikasa` no PATH — tipicamente `%USERPROFILE%\.copper\bin`)
3. **Mocida** instalado (libs em `%LOCALAPPDATA%\Programs\Mocida` ou via `MOCIDA_*`)
4. **`mui-dev`** (ou codegen path) para renderizar `.mika` UI — ver abaixo se faltar

## Rodar o host (funciona hoje)

```powershell
cd apps\remote-control\host
npm install
npm start
# ou: ..\scripts\run-host.ps1
```

- HTTP health: `http://127.0.0.1:7788/health`
- Listagem: `POST /v1/fs/list` com `{"path":"C:\\Users\\Public"}`
- Sessão: `ws://127.0.0.1:7788/session` (JSON framing em `host/src/protocol.ts`)

Smoke:

```powershell
# terminal 1
..\scripts\run-host.ps1
# terminal 2
..\scripts\smoke-host.ps1
```

Mensagens WebSocket úteis:

```json
{"type":"fs.list","path":"C:\\Users\\Public","requestId":"1"}
{"type":"shell.exec","cmd":"dir","cwd":"C:\\Users\\Public","requestId":"2"}
{"type":"agent.launch","agentId":"cursor","prompt":"list files","cwd":"C:\\Users\\Public","requestId":"3"}
```

## Rodar a UI (Mikasa)

```powershell
cd <repo mikasa>
mikasa run apps/remote-control/ui/remote-control.mika
# ou: apps\remote-control\scripts\run-ui.ps1
```

A UI é um stub de navegação (pareamento → pastas / terminal / agentes / sessão). A ponte nativa UI↔WebSocket ainda não está ligada — use o host via `ws` / curl enquanto isso.

Se `mikasa run` não achar `mui-dev`:

```
Set MUI_DEV_BIN to a built mui-dev executable, or place mocida-rs next to mikasa.
```

Alternativa: codegen nativo

```powershell
mikasa -c -r apps/remote-control/ui/remote-control.mika
```

(precisa do toolchain mocida completo no PATH de build.)

## Configuração

| Arquivo | Função |
| --- | --- |
| `shared/shares.json` | Pastas permitidas no host (ACL) |
| `shared/agents.json` | Templates de comando por agente (`{prompt}`, `{cwd}`) |

Edite `agents.json` para apontar aos CLIs reais (`cursor agent`, `claude`, `codex`, etc.).

## Transporte (MVP → alvo)

- **Hoje:** WebSocket em loopback (`127.0.0.1`), framing JSON estável.
- **Alvo:** WebRTC data channels (P2P) + sinalização + TURN/relay opcional, E2E — ver plano no Project store.

## Fora de escopo (este pass)

Relay fleet de produção, screen sharing, clientes mobile, chat polido de agentes.
