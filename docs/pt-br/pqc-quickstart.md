# Estabelecimento de chaves pós-quântico

[English](../en/pqc-quickstart.md)

Use o módulo `pqc` para experimentar o **ML-KEM-768**, mecanismo de encapsulamento de chaves especificado no [NIST FIPS 203](https://csrc.nist.gov/pubs/fips/203/final). Ele chama o provedor AWS-LC-RS já fixado no projeto; o Mikasa não implementa o algoritmo. Usar o algoritmo padronizado não significa que esta compilação do SDK ou esta configuração do provedor tem validação FIPS.

O ML-KEM estabelece um segredo compartilhado. Não cifra arquivos ou mensagens de aplicativo, não assina, não autentica a outra parte nem a chave pública e, sozinho, não cria um canal seguro. Terminar o desencapsulamento não prova que a chave ou o texto encapsulado veio de quem você esperava. Em produção, use um protocolo autenticado estabelecido e confirme a identidade da chave separadamente. Este exemplo só exercita a API localmente.

## Experimente o estabelecimento de chaves local

Use executáveis do Mikasa e do Astra da mesma revisão deste guia, compilados com o provedor incluído. Se uma CLI antiga não reconhecer `pqc`, use o SDK correspondente; não troque pelo módulo legado nem por conta própria implemente o algoritmo. Com Cargo disponível, `mikasa run --backend rust` usa o Rust gerado.

Para compilar o Rust gerado no Windows x64, tenha Cargo e as ferramentas C/C++ do MSVC. O build x86-64 pode usar os objetos NASM incluídos pelo provedor quando o NASM local não estiver disponível. Consulte os [requisitos do provedor no Windows](https://aws.github.io/aws-lc-rs/requirements/windows.html) para outras configurações. Um Astra pré-compilado compatível pode rodar o exemplo na VM sem Cargo.

[ml-kem-768.mika](../../examples/mikasa/ml-kem-768.mika)

```mika
import { keygen, public_key, export_public_key, import_public_key, encapsulate, decapsulate, derive_key_bytes } from @pqc

func main() {
    recipient = keygen().unwrap()
    recipient_public = public_key(&recipient).unwrap()
    public_wire = export_public_key(&recipient_public).unwrap()
    sender_key = import_public_key(public_wire).unwrap()
    outgoing = encapsulate(&sender_key).unwrap()
    label = "mikasa-local-example"
    sender_bytes = derive_key_bytes(&outgoing.1, label).unwrap()
    receiver_secret = decapsulate(&recipient, outgoing.0).unwrap()
    receiver_bytes = derive_key_bytes(&receiver_secret, label).unwrap()
    println("ML-KEM-768 exchange complete")
}
```

```sh
astra run examples/mikasa/ml-kem-768.mika
mikasa run --backend rust examples/mikasa/ml-kem-768.mika
```

Saída esperada: `ML-KEM-768 exchange complete`.

## Chamadas usadas neste guia

| Chamada | Resultado em caso de sucesso |
| --- | --- |
| `keygen()` | Gera a chave privada de quem recebe. |
| `public_key(&private)` | Obtém a chave pública correspondente. |
| `export_public_key(&public) / import_public_key(bytes)` | Transporta só os bytes da chave pública. |
| `encapsulate(&public)` | Retorna o texto encapsulado e o segredo opaco de quem envia. |
| `decapsulate(&private, ciphertext)` | Retorna o segredo opaco de quem recebe. |
| `derive_key_bytes(&secret, context)` | Retorna 32 bytes secretos derivados. |

## Trate chaves, texto encapsulado e erros

Só a chave pública (1.184 bytes) e o texto encapsulado (1.088 bytes) podem ser transportados. São representados por `Vec<i64>` com inteiros de 0 a 255, não por texto Unicode. Preserve os bytes exatos. Formato inválido é um erro, não motivo para tentar um algoritmo antigo.

Chaves privadas e segredos compartilhados brutos são valores opacos, não dados para transporte. O exemplo imprime apenas uma mensagem de conclusão, não uma confirmação de autenticação nem uma comparação de segredos. O módulo não exporta diretamente o segredo bruto do KEM, não persiste chaves, não assina, não cifra e não monta protocolos.

Se o protocolo estabelecido aceitar essa interface, `derive_key_bytes(&secret, context)` usa o HKDF-SHA-256 do provedor com separação de domínio fixa do módulo e um contexto UTF-8 de 1 a 128 bytes. Os dois lados precisam combinar o contexto exato; finalidades distintas devem ter rótulos combinados diferentes. O resultado contém 32 bytes de material secreto, não uma impressão digital pública. É um vetor comum sob responsabilidade de quem chama: não registre, não transmita e não presuma que será apagado da memória.

Interoperabilidade: a chave pública e o texto encapsulado usam o formato padrão do ML-KEM-768. A derivação para a aplicação é específica da Mikasa: HKDF-SHA-256 da AWS-LC com salt vazio, e `info` formado pelos bytes ASCII de `mikasa:pqc:ml-kem-768:key-derivation:v1`, um byte NUL e os bytes UTF-8 exatos do contexto. O mesmo segredo compartilhado com o mesmo contexto produz sempre os mesmos 32 bytes de chave. Se a outra ponta usar essa derivação, deve usar os mesmos parâmetros.

O exemplo local usa `unwrap()` para mostrar só os passos essenciais. Em aplicativos, trate o `Result`; por exemplo, lide com `pqc_invalid_public_key`, `pqc_invalid_ciphertext` e `pqc_invalid_context` sem registrar os bytes recebidos e interrompa a operação se o provedor retornar erro.

## Compatibilidade por backend

| Backend | Disponibilidade |
| --- | --- |
| Mikasa com Rust gerado | Disponível com o SDK correspondente e a ferramenta Rust. |
| VM comum do Astra a partir do fonte | Disponível por astra run em um .mika puro. |
| AOT explícito com código de máquina e host | [Perfil fechado ML-KEM-768](astra-hosted-native-pqc.md), com `--allow-ml-kem768`; plano de fonte restrito e identificadores opacos de chaves derivadas, não a API comum de vetores de bytes. |
| JIT explícito com host | [Perfil fechado JIT](astra-jit-pqc.md), com `--allow-ml-kem768`; mesmo plano de fonte restrito. |
| Artefatos Astra, AOT standalone, JIT comum, ownership verificado, modo guardado ou teste determinístico | Não disponível pela API comum de PQC. Não há troca automática de provedor ou backend. |

Esta primeira versão não modela a fonte de aleatoriedade do provedor nos efeitos de `#[needs(...)]`. Uma função anotada que chama o módulo ainda é recusada; isso não é um sinal para afrouxar exigências de efeitos do projeto.

[Recomendações do NIST sobre encapsulamento de chaves](https://csrc.nist.gov/pubs/sp/800/227/final).
