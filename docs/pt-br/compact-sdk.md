# Como gerar um SDK Mikasa menor

[English](../en/compact-sdk.md) · [Instalação](INSTALL.md)

Para distribuir os executáveis **das ferramentas** `mikasa` e `astra` com
menos bytes, use o perfil opcional `compact-sdk` na raiz do repositório:

```sh
git submodule update --init
cargo build --locked --profile compact-sdk -p mikasa --bin mikasa -p astra-vm --bin astra
```

Os executáveis ficam em `target/compact-sdk/` (ou na pasta correspondente
sob `CARGO_TARGET_DIR`). O perfil herda as otimizações de release e remove símbolos.
Não muda os recursos selecionados, o comportamento de panic, a análise de
empréstimos nem as verificações de execução. Recursos opcionais, como JIT,
não são ativados automaticamente. Para depurar com os símbolos habituais,
use `--release`. O perfil não ativa ThinLTO.

É uma compilação **do compilador** com Rust/Cargo, não uma autocompilação.
Aplicativos emitidos com `astra native` **não** incluem essas ferramentas;
para avaliar o limite de tamanho de um aplicativo, meça o arquivo emitido.

## Reproduzir o teste de uso (Linux x86-64)

```sh
printf '%s\n' 'func int answer() { return 42 }' 'println!("{}", answer())' > answer.mika
target/compact-sdk/mikasa inspect answer.mika --function answer --format json
target/compact-sdk/astra run answer.mika
target/compact-sdk/astra native answer.mika -o answer
./answer
wc -c < answer
```

A inspeção deve retornar `func int answer()`; tanto a VM como o executável
devem imprimir `42`. O tamanho e os tempos dependem da plataforma, do
código e das opções de compilação.

### Exemplo medido

Linux x86-64, rustc 1.100.1, dependências travadas, recursos padrão (sem JIT),
código do SDK correspondente à revisão `5aa9e3b`. Os números são bytes em
disco. O binário release comparado veio das mesmas fontes do compilador em `aced936`.

| Ferramenta | Release | Release + ThinLTO + strip (experimento) | compact-sdk | Redução sobre release |
|---|---:|---:|---:|---:|
| mikasa | 24.571.856 | 19.511.664 | 19.310.448 | 21,4% |
| astra | 20.681.176 | 16.152.984 | 16.000.200 | 22,6% |

Nenhuma das ferramentas ficou abaixo de 1 MB. Não adotamos ThinLTO porque
ambas ficaram menores só com a remoção de símbolos. Os três perfis passaram no
teste acima e emitiram o mesmo programa nativo de 624 bytes. Em 31 execuções
alternadas por perfil, com cache aquecido, compilando e gravando esse arquivo
(5 aquecimentos por perfil excluídos), as medianas foram 2,00 ms para release
e 1,97 ms para compact-sdk. Isso não comprova ganho geral de velocidade.
