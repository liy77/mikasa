# Fatias compartilhadas no Astra

[English](../en/astra-slices.md)

`parte = &valores[inicio..fim]` empresta uma faixa de um proprietário
local `Vec<int>` ou `Vec<bool>`, sem alocar outro vetor nem copiar seus
elementos. O início é inclusivo e o fim, exclusivo: `[2..2]` é vazio.
Os limites são avaliados uma vez e validados na criação, mesmo que a
fatia não seja lida. Um índice tem de estar dentro da **fatia**, não
apenas dentro do vetor. O Astra aceita índices inteiros; no Rust gerado
variáveis usadas como índices precisam ser compatíveis com `usize`.

Use `parte[i]`, `parte.len()` ou `parte.is_empty()`. O empréstimo
compartilhado não permite alterar, mover nem descartar o vetor enquanto
a fatia ainda for usada. Após o último uso, é possível voltar a alterá-lo.
Não há fatias mutáveis, aninhadas, armazenadas em campos ou em vetores.

Uma projeção pode retornar uma fatia de **um único vetor emprestado** e receber limites como parâmetros inteiros:

```mikasa
func<'a> meio(v: &'a Vec<int>, inicio: usize, fim: usize) -> &'a [int] {
    return &v[inicio..fim]
}
```

Neste recorte o corpo precisa consistir nesse único retorno, com limites
que sejam literais inteiros ou nomes dos parâmetros inteiros. Os argumentos
são avaliados uma única vez, da esquerda para a direita, inclusive se um
parâmetro aparecer duas vezes no intervalo. A fatia deve manter o lifetime
e o tipo de elemento do vetor. Use o resultado
diretamente numa declaração local, como `parte = meio(&valores, 1, 3)`.
O Astra verifica a origem no corpo e insere a projeção no ponto de chamada.
O acesso continua usando o mesmo proprietário e as verificações normais
de empréstimo e índice. Não há uma ABI geral para referências retornadas.

Exemplo: [borrowed_slices.mika](../../examples/mikasa/borrowed_slices.mika).
