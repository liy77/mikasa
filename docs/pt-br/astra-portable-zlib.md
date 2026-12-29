# Zlib binário na VM e no transpiler

[English](../en/astra-portable-zlib.md)

`zlib_bytes` trabalha com vetores de bytes, inclusive valores acima de 127
e bytes zero. As duas funções devolvem `Result<Vec<u8>, string>`:

```mika
import { zlib_compress_bytes, zlib_decompress_bytes } from @zlib_bytes

func main() {
    compressed = zlib_compress_bytes(vec![0, 255, 65]).unwrap()
    original = zlib_decompress_bytes(compressed, 3).unwrap()
    println(original[1]) // 255
}
```

Faça o decode com o menor limite de saída que seu programa aceitar.
A entrada da compressão tem até 1 MiB; a entrada já comprimida pode ter
até 1 MiB + 64 KiB. O limite de saída solicitado vai de zero a 2 MiB.
O decoder retorna erro para truncamento, checksum inválido, dados após o
fim do fluxo ou tentativa de ultrapassar a capacidade. Não aceita gzip,
DEFLATE cru, fluxos concatenados nem dicionários predefinidos.

A VM e o projeto Rust gerado usam o mesmo codec: compressor nível 1 de miniz_oxide 0.8.9 e descompressor estrito zlib-rs 0.6.10, sem subprocessos. O transpilador adiciona as dependências somente quando a fonte importa zlib_bytes.
0.8.9, com o lockfile do projeto, sem subprocesso nem FFI. A VM embute
a biblioteca e roda sem Cargo; o transpiler só adiciona a dependência
ao projeto Rust quando a fonte importa `zlib_bytes`.

No Mikasa Native Linux x86-64, use a [biblioteca Mikasa `zlib`](astra-native-zlib.md)
baseada no banco de bytes. As duas interfaces interoperam pelo formato
RFC 1950, mas não usam os mesmos tipos de parâmetro.

Para níveis 0–12 com libdeflate nativo e banco de bytes, consulte [zlib rápido e DEFLATE](native_services_zlib_fast.md).
