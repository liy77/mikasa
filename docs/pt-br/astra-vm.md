# Astra VM

Astra é a máquina virtual do Mikasa. Use `astra run` para experimentar uma função, conferir a saída de um exemplo ou executar um pacote em uma máquina que já tenha o Astra instalado.

## Native ou VM?

| Tarefa | Mikasa Native | Astra VM |
| --- | --- | --- |
| Rodar o código | `mikasa run main.mika` compila antes de executar | `astra run main.mika` executa na VM |
| Distribuir | O executável contém instruções para o sistema e a CPU de destino | O arquivo `.ast` precisa de uma versão compatível do Astra |
| Escolher | Para entregar um executável, comece pelo Native | Para testar e compartilhar com quem usa Astra, use a VM |

## Mesmo programa, dois comandos

Salve o código em `main.mika`. Cada comando imprime `42`.

```mikasa
func main() {
    println(6 * 7)
}
```

```shell
mikasa run main.mika
astra run main.mika
```

Um executável independente pode ser iniciado sem o compilador. Um programa que usa serviços do host precisa desse suporte no destino. Os dois modos usam os mesmos nomes de importação. A permissão de acesso aos recursos continua sob controle do sistema operacional.

## Compartilhar um pacote da VM

Escolha um nome de saída novo. O segundo comando usa o pacote e dispensa os arquivos-fonte.

```shell
astra build main.mika -o app.ast
astra run app.ast
```

O pacote não contém o Astra. Se o programa acessa arquivos, dispositivos ou bibliotecas externas, eles também precisam estar disponíveis no destino. Execute somente pacotes de origem confiável.

## Onde entra o JIT?

Com o recurso JIT instalado, `mikasa jit main.mika` e `astra jit main.mika` compilam em memória durante a execução. O comando normal do Astra continua usando a VM. Para gerar Rust e usar o Cargo, escolha `mikasa run --backend rust main.mika`.
