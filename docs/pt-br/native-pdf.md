# Documentos PDF (@pdf)

[English](../en/native-pdf.md)

`PdfDocument` cria, lê e compõe documentos PDF reais em código Rust nativo usando lopdf 0.38, sem executar programas externos, navegador ou subprocessos. A classe gerenciada é compartilhada entre Astra VM, VM com ownership, JIT opcional, execução nativa PE/ELF com serviços e Rust gerado. Não funciona em binários nativos autônomos sem serviços.

## Introdução

```mika
import { PdfDocument } from @pdf

func main() {
    doc = PdfDocument::create()
    page = doc.addPage(595,842)
    _title = doc.setTitle("Quarterly report")
    _text = doc.text(page,40,790,24,"Mikasa PDF")
    _line = doc.line(page,40,775,555,775,2,255)
    _rect = doc.rect(page,40,700,100,40,16711680,true)
    println(doc.save("report.pdf"))
    _closed = doc.close()
    read = PdfDocument::open("report.pdf")
    println(read.pageCount())
    println(read.extractText(1))
    _read_closed = read.close()
}
```

Execute com `mikasa run --services main.mika` (compilação nativa com serviços), `mikasa run --backend vm main.mika` ou `mikasa build --backend rust main.mika`. O exemplo completo está em `examples/native/pdf_documents.mika`.

## API

| Método | Resultado |
| --- | --- |
| `PdfDocument::create()` / `PdfDocument::open(path)` | Novo documento independente; verifique `valid()` antes de usar. |
| `status()` / `valid()` / `close()` | Código de status, validade e liberação explícita. Cópias referenciam o mesmo recurso e ficam inválidas após fechar. |
| `addPage(width,height)` | Número da página começando em 1 ou status negativo; dimensões em pontos. Só em documentos novos. |
| `pageCount()` / `pageWidth(page)` / `pageHeight(page)` | Contagem e tamanho arredondado da MediaBox sem rotação. |
| `text(page,x,y,size,value)` | Texto preto em Helvetica. Coordenadas em pontos a partir do canto inferior esquerdo. |
| `textColor(page,x,y,size,color,value)` | Texto com cor RGB de 24 bits (`0xRRGGBB`). |
| `line(page,x1,y1,x2,y2,width,color)` | Desenha uma linha. |
| `rect(page,x,y,width,height,color,fill)` | Retângulo preenchido ou contornado. |
| `image(page,x,y,width,height,path)` | Decodifica PNG/JPEG e desenha imagem RGB real; transparência composta sobre branco. |
| `setMetadata(key,value)` / `metadata(key)` / `metadataLength(key)` | Metadados: `0` título, `1` autor, `2` assunto, `3` palavras-chave, `4` criador, `5` produtor. |
| `setTitle(value)` / `setAuthor(value)` / `title()` / `author()` | Atalhos de metadados. |
| `textLength(page)` / `extractText(page)` | Comprimento UTF-8 em bytes e texto efetivamente extraído. Em falha, retorna string vazia; comprimento retorna o status negativo preciso. |
| `split(first,last)` | Intervalo inclusivo de páginas, começando em 1, num documento novo. |
| `merge(other)` | Novo documento independente com as páginas de self seguidas pelas de other. |
| `save(path)` | Grava bytes de PDF válidos; retorna `0` ou código negativo. |

Métodos de criação de conteúdo retornam `0` em sucesso, exceto `addPage`, que retorna o número positivo. `open`, `split` e `merge` produzem documentos de conteúdo somente leitura: podem ser lidos, salvos, divididos e mesclados, mas não alterados com desenho ou setters de metadados. Fontes ficam intactas. Documentos divididos/mesclados copiam recursos de páginas simples e MediaBox/CropBox/Rotate herdados, com novo catálogo e metadados. Formulários, estrutura marcada, conteúdo opcional, anotações e ações de página são rejeitados; marcadores, links de catálogo, assinaturas e demais recursos de catálogo não são preservados. Não é um editor PDF geral sem perdas nem um sanitizador. Salvar reescreve o PDF e pode invalidar assinaturas digitais.

## Codificação, limites e erros

Helvetica usa o repertório PDF WinAnsi (acentos latinos incluindo português e pontuação ocidental). Caracteres fora desse repertório retornam `-7` em vez de gerar texto corrompido. Para novas linhas chame `text` com coordenadas diferentes. Metadados usam codificação textual PDF, com BOM UTF-16BE para Unicode. A extração depende da fonte e dos mapeamentos do PDF original: não inclui OCR, extração de imagens escaneadas, garantia de ordem de leitura, reconstrução de layout, PDFs criptografados, renderização ou fontes incorporadas. Abra apenas arquivos PDF locais confiáveis: os limites de tamanho e de recursos pós-leitura não tornam o descompressor externo uma sandbox.

Até 16 documentos ativos, 256 páginas por documento, 8.192 objetos por documento, arquivo de entrada/saída até 16 MiB, armazenamento limitado de streams, 256 KiB por transferência de texto e 4 KiB por metadado/caminho. Imagens PNG/JPEG de entrada até 2048×2048. Páginas de 1–14.400 pontos. Códigos: `-2` handle inválido, `-3` argumento inválido, `-4` falha de I/O, `-5` erro PDF/codec, `-6` limite de recurso, `-7` recurso/caractere não suportado, `-9` banco insuficiente. Campo de metadados ausente retorna erro em `metadataLength`. Verifique o status e feche cada documento após o uso.

## API bruta do Astra

Prefira a classe gerenciada; os wrappers abaixo são exclusivos do Astra.

```mika
func int pdf_create()
func int pdf_status(handle: int)
func int pdf_close(handle: int)
```

## Elipses vetoriais, círculos e metadados

`doc.ellipse(page,cx,cy,rx,ry,color,fill)` e
`doc.circle(page,cx,cy,radius,color,fill)` desenham caminhos fechados
independentes da resolução por quatro segmentos de Bézier cúbica (a aproximação
convencional do círculo). Coordenadas do centro estão em pontos PDF; os raios
devem ser positivos, até 14.400 pontos; cores são RGB de 24 bits. Preenchimento
sólido ou contorno com espessura de um ponto. Geometria inválida ou página
inexistente retorna -3; documentos importados, mesclados ou divididos são
somente leitura e rejeitam alterações com -7. Sucesso retorna 0.

`setSubject`, `setKeywords`, `setCreator` e os getters correspondentes
`subject`, `keywords`, `creator` usam metadados Unicode verificados,
inclusive textos não ocidentais.

```mika
import { PdfDocument } from @pdf
func main() {
    doc = PdfDocument::create()
    page = doc.addPage(200,120)
    println(doc.ellipse(page,70,60,40,20,16711680,true))
    println(doc.circle(page,150,60,25,255,false))
    println(doc.setSubject("Curves"))
    println(doc.save("shapes.pdf"))
    _close = doc.close()
}
```

Saída esperada: quatro status zero e um PDF real com oito operações de curva
cúbica. É criação vetorial, não renderização de PDF nem editor de documentos
importados. Veja o [exemplo de conformidade](../../examples/native/image_pdf_advanced.mika).
