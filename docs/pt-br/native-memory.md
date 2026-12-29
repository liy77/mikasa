# Operações de memória verificadas (@mem, @alloc, @ptr)

[English](../en/native-memory.md)

Essas APIs implementadas em Mikasa operam sobre vetores de bytes lógicos
Vec<int> e offsets. Não exigem chamadas ao alocador do sistema operacional,
serviços hospedados ou ponteiros estrangeiros. O mesmo código portátil é
destinado à VM, Rust gerado e Native AOT independente. Não são as APIs de
ponteiros brutos e alocadores arbitrários do Rust. No Rust gerado, os imports
resolvem os [módulos Rust reais](precise-stdlib.md).

| Módulo | Função | Resultado |
| --- | --- | --- |
| @mem | is_aligned_offset(offset, alignment) | Verifica offset não negativo e alinhamento potência de dois positiva |
| @mem | padding_needed_for(offset, alignment) | Quantidade lógica de bytes de preenchimento |
| @mem | align_up(offset, alignment) | Arredonda offset lógico para cima, verificando overflow |
| @mem | array_layout_size(element_size, alignment, count) | Passo alinhado multiplicado pela quantidade, verificado |
| @mem | checked_range(length, offset, count) | Verifica intervalo semiaberto sem overflow |
| @alloc | alloc_byte_limit() | 65.536 bytes lógicos |
| @alloc | alloc_zeroed_bytes(size) | Novo vetor preenchido com zero |
| @alloc | alloc_filled_bytes(size, byte) | Novo vetor preenchido com byte 0–255 |
| @alloc | resize_bytes(&data, size) | Novo vetor próprio, preserva prefixo e completa com zero |
| @ptr | read_byte(&data, offset) | Valor do byte |
| @ptr | read_i64_le(&data, offset) | Inteiro de 64 bits com sinal little-endian (8 bytes) |
| @ptr | write_byte(&data, offset, value) | Novo vetor com um byte substituído |
| @ptr | write_i64_le(&data, offset, value) | Novo vetor com oito bytes substituídos |
| @ptr | copy_within_bytes(&data, source, target, count) | Novo vetor com cópia sobreposta a partir do original |
| @ptr | zero_range_bytes(&data, offset, count) | Novo vetor com um intervalo zerado |

O alinhamento serve ao cálculo de layout lógico, não constitui garantia
de endereço real alinhado ou de ABI C de outro tipo. Cada byte lógico é
armazenado como elemento int; os limites de heap continuam valendo.
As operações não expõem memória não inicializada ou handle de alocação.
As regras normais de vida dos vetores liberam a memória.

Todos os bytes de entrada são validados (até 65.536, elementos 0 a 255).
Offsets e quantidades são verificados antes de alocar ou acessar.
Intervalos vazios no final são válidos. O vetor original emprestado não
muda nem em sucesso; o chamador decide se o substitui pela cópia. Zerar a
cópia não apaga com segurança a memória original.

Códigos Result: 1 tamanho/intervalo/índice inválido, 2 byte inválido,
3 alinhamento inválido, 4 overflow de inteiro com sinal.

```mikasa
import { alloc_zeroed_bytes } from @alloc
import { write_byte } from @ptr
import { align_up } from @mem

func int padded() {
    return match align_up(13,8) { Ok(n) => n, Err(e) => -e }
}
func int sample() {
    return match alloc_zeroed_bytes(4) {
        Ok(data) => edit(&data),
        Err(e) => -e
    }
}
func int edit(data: &Vec<int>) {
    return match write_byte(data,1,42) {
        Ok(copy) => copy[1],
        Err(e) => -e
    }
}
func main() {
    println(padded())
    println(sample())
}
```

O [exemplo de regressão](../../examples/mikasa/native-memory.mika) cobre
limites, byte inválido, alocação vazia e máxima, alinhamento, overflow,
sobreposição nas duas direções e extremos little-endian com sinal.

## Composição de layouts e ordem dos bytes

A API standalone ampliada compõe layouts lógicos verificados sem expor
endereços físicos. Copia, une e recorta vetores de bytes; lê e grava
inteiros com sinal de 8/16/32/64 bits ou sem sinal de 8/16/32 bits, nas
duas ordens de bytes. Largura/faixa inválida retorna Err(1), elemento
fora dos bytes Err(2), alinhamento inválido Err(3), e valor fora da
representação Err(4). Um inteiro sem sinal de 64 bits não cabe no
resultado int com sinal e não é aceito.

| Módulo | Funções adicionais |
| --- | --- |
| @mem | layout_extend_offset, layout_extend_size, layout_max_alignment, align_down, ranges_overlap |
| @alloc | clone_bytes, concat_bytes, slice_bytes |
| @ptr | read_signed(data,offset,width,big_endian), read_unsigned, write_signed(data,offset,width,value,big_endian), write_unsigned, fill_range_bytes |

Por exemplo, read_signed(&bytes,0,2,true) interpreta dois bytes como um
inteiro com sinal big-endian. A gravação devolve um novo vetor; o
original permanece intacto. A extensão do layout não inclui padding
final; use align_up na extensão com o maior alinhamento se necessário.

Veja a [regressão standalone ampliada](../../examples/mikasa/native-memory-extended.mika).
