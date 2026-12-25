# SDK com frontend leve (opcional)

[English](../en/frontend-sdk.md)

O processo completo do compilador Mikasa inclui parser, runtime, GPU, rede,
WASM e outras bibliotecas. Carregar esses componentes é desnecessário em
`jq`, `grep`/`rg`, `awk`, `fd` e `du`. O executável leve `mikasa` do SDK usa
a mesma crate `mikasa-tools` do compilador e do Astra, executando diretamente
as ferramentas. Os outros comandos encaminham argumentos, diretório atual,
ambiente e streams ao compilador fixado no mesmo diretório. Em Unix, há
substituição do processo (`exec`); em Windows, preserva-se o status do filho.

Compile o pacote completo, opcional, a partir do repositório com submódulos:

```sh
python3 scripts/build-frontend-sdk.py --out dist/mikasa-frontend-sdk \
    --archive dist/mikasa-frontend-sdk.tar.gz --with-lsp
./dist/mikasa-frontend-sdk/bin/mikasa --version
./dist/mikasa-frontend-sdk/bin/mikasa grep -F WARN messages.txt
./dist/mikasa-frontend-sdk/bin/mikasa run examples/mikasa/astra-hello.mika
```

No Windows, use `--archive dist/mikasa-frontend-sdk.zip` e o `.exe` do pacote.
O script compila o compilador completo, Astra e frontend em release, confere
SHA-256 dos executáveis copiados e prepara o pacote completo antes de publicar
o diretório. `sdk.json` registra revisão, alvo, nome fixado do compilador e
hashes dos binários. Mantenha `bin/` junto: não renomeie ou mova apenas o
compilador. Extraia o pacote e adicione `bin` ao PATH como no SDK convencional.

Essa distribuição permanece opcional enquanto a integração com releases e
atualizador é avaliada. O `cargo build --release --bin mikasa`, o download
único e o instalador convencionais continuam funcionando. No SDK leve,
`mikasa update` recusa substituir apenas o compilador: instale um novo
pacote completo para evitar versões incompatíveis. Nenhum processo externo
é chamado para ferramentas diretas, mesmo se o compilador estiver ausente.

## Medição original do pacote Linux WSL2 (histórico)

O frontend foi medido separadamente do compilador convencional, não como
um executável de teste renomeado. O compilador, Astra e frontend reais foram
compilados, empacotados e extraídos; o harness conferiu o manifesto instalado
e os hashes dos binários. A saída e o status foram verificados em cada caso.

- [Quatro cargas CLI padrão](../benchmarks/cli-tools-frontend-sdk.json)
- [Todos os 13 cenários grep](../benchmarks/grep-frontend-sdk-variants.json)
- [Seis medições de encaminhamento ao compilador](../benchmarks/frontend-sdk-delegation.json)
- [Procedência, hashes e métricas do loader](../benchmarks/frontend-sdk-build.json)

Neste host, o frontend reduziu o executável direto de 43,9 MB para 4,28 MB
e as relocações relativas ELF de 53.249 para 12.465. A mediana de grep
padrão foi 6,918 ms contra 8,126 ms do Mikasa convencional, 12,856 ms do
ripgrep e 9,427 ms do Blood. O frontend melhorou os 13 cenários adicionais
frente à versão convencional, venceu ambos os concorrentes em oito e o Blood
em nove. Arquivos grandes sem correspondências, buscas esparsas e transição
para buscas esparsas favoreceram Blood nessa rodada; arquivo pequeno sem correspondências
ficou levemente atrás de ripgrep. O encaminhamento ao compilador acrescentou
cerca de 0,9–1,3 ms de latência, motivo pelo qual o pacote é opcional. Os
resultados identificam explicitamente a distribuição medida.

No Linux foram validadas ferramentas diretas, check/run/build/init/doctor/help/version,
um ELF nativo emitido e addon Node-API carregado por Node real. No Windows,
frontend, ferramentas e encaminhamento foram validados com compilador
compatível compilado separadamente, incluindo PE nativo e Node-API. O benchmark
do pacote completo e os resultados de desempenho apresentados são Linux-only.

## Histórico do grep: busca posicional esparsa

A atualização usa leituras posicionais com uma busca antecipada limitada. A
versão escolhida só admite a busca após 1 MiB de comportamento esparso,
reduzindo o custo de transições para entradas densas. O frontend real foi
recompilado; o núcleo e Astra do SDK anterior permanecem fixados no pacote
medido. Não é uma recompilação integral do novo compilador.

- 20 amostras: 13/13 medianas contra Blood e ripgrep; p95 contra Blood em 11/13.
- Confirmação de 40 amostras: 12/13 contra Blood e 13/13 contra ripgrep
  (Blood liderou arquivo grande sem correspondências, 8,93 vs 9,41 ms).
- Uma rodada anterior sem compilação externa no início também mostrou 13/13;
  as duas rodadas da versão escolhida coincidiram com uma compilação externa.
- As quatro cargas primárias também lideraram por mediana nesta rodada,
  com verificação de saída e status. O encaminhamento ao mesmo núcleo
  acrescentou cerca de 1-1,3 ms.

Não é uma garantia universal de velocidade. Consulte os dados individuais:

- [Rodada selecionada](../benchmarks/grep-scout-formal-v2-concurrent.json)
- [Confirmação independente](../benchmarks/grep-scout-confirm-v2-concurrent.json)
- [Quatro cargas CLI](../benchmarks/grep-scout-primary-v2-concurrent.json)
- [Delegação](../benchmarks/grep-scout-delegation-v2-concurrent.json)
- [Procedência e hashes históricos](../benchmarks/grep-scout-v2-build.json)


## SDK completo atual

Um SDK completo recompilado na revisão `6c1281f` ficou à frente de Blood e
ripgrep nas medianas das 13 cargas de grep tanto na [primeira rodada de 40
amostras](../benchmarks/grep-sdk-6c-main.json) quanto na [repetição separada](../benchmarks/grep-sdk-6c-repeat.json).
O p95 venceu Blood em 11/13 e 13/13 casos, respectivamente. As quatro [cargas
CLI principais](../benchmarks/grep-sdk-6c-primary.json) também lideraram por
mediana em uma rodada de 20 amostras. O executável convencional da mesma
revisão venceu Blood em 4/13 medianas na sua [rodada de grep](../benchmarks/grep-standalone-6c.json).
Os tempos incluem inicialização e descrevem esta máquina e estas cargas.
O [manifesto e os hashes](../benchmarks/grep-scout-build.json) e a [delegação
ao compilador](../benchmarks/grep-sdk-6c-delegation.json) preservam a
identidade do pacote e todas as amostras.
