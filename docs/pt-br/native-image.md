# Manipulação de imagens (@image)

[English](../en/native-image.md)

A classe gerenciada Image armazena pixels RGBA8 verificados em memória real do host e usa image-rs 0.25.10 para decodificação, codificação PNG/JPEG/BMP/WebP/GIF/TIFF/QOI e operações de imagem. A mesma classe para arquivos e pixels funciona na VM Astra, VM owned, JIT opcional, AOT nativo PE/ELF com serviços e transpilador Rust. Não executa programas externos nem simula GPU.

## Exemplo visual com codecs reais

A [amostra reproduzível](https://github.com/liy77/mikasa/blob/main/examples/native/image_codec_showcase.mika) rasteriza um SVG local de 320 × 180 e grava cinco formatos. Estes recortes são os arquivos realmente codificados, não uma simulação; os tamanhos pertencem apenas a esta amostra. O quadriculado evidencia a transparência; JPEG descarta o alfa.

![Cinco resultados reais de SVG para PNG, JPEG, WebP, TIFF e QOI](https://liy77.github.io/mikasa/assets/native-image-codec-showcase.png)

[Registro de tamanhos e SHA-256](https://github.com/liy77/mikasa/blob/main/docs/image-codec-showcase.json).


## Comece aqui

```mika
import { Image } from @image

func main() {
    original = Image::open("input.png")
    if original.valid() {
        preview = original.resize(256,256,4)
        if preview.valid() {
            println(preview.save_png("preview.png"))
            preview.close()
        }
        original.close()
    }
}
```

Execute fonte confiável com `mikasa run --services main.mika` em um host x86-64 suportado. Para VM use `mikasa run --backend vm main.mika`; para Rust, `mikasa run --backend rust main.mika`. O [exemplo portável](../../examples/native/image_manipulation.mika) cria, altera, salva e carrega arquivos PNG/JPEG reais, além de verificar pixels sem perdas.

## Métodos da classe Image

Os pixels são inteiros de `0..4294967295`, representando `0xRRGGBBAA` (vermelho, verde, azul, alfa). Coordenadas começam em zero no canto superior esquerdo. O leitor identifica formatos pela assinatura real, não pela extensão. PNG e WebP lossless preservam alfa; JPEG descarta alfa e tem compressão com perdas. Não há garantia de orientação EXIF ou conversão de perfil ICC.

| Método | Operação |
| --- | --- |
| `Image::create(width,height,rgba)` | Nova imagem RGBA8 preenchida |
| `Image::open(path)` | Decodifica PNG/JPEG/BMP/WebP/GIF/TIFF/QOI de um arquivo regular |
| `status()`, `valid()` | 0 para handle ativo; negativo em erro; bool como atalho |
| `width()`, `height()`, `byte_length()` | Dimensões e bytes RGBA |
| `get_pixel(x,y)`, `set_pixel(x,y,rgba)` | Leitura/escrita de pixel com limites |
| `fill(rgba)` | Preenche a imagem existente |
| `copy()` | Cópia independente |
| `resize(width,height,filter)` | Nova imagem: 0 vizinho próximo, 1 triângulo, 2 Catmull-Rom, 3 gaussiano, 4 Lanczos3 |
| `crop(x,y,width,height)` | Nova imagem; recorte deve caber na entrada |
| `flip_horizontal()`, `flip_vertical()` | Nova imagem espelhada |
| `rotate90()`, `rotate180()`, `rotate270()` | Nova imagem rotacionada no sentido horário |
| `grayscale()` | Tons de cinza com luminância inteira (77R+150G+29B+128)/256, preserva alfa |
| `invert()` | RGB invertido, preserva alfa |
| `save_png(path)`, `save_jpeg(path,quality)` | Grava arquivos reais; qualidade 1–100; 0 em sucesso |
| `close()` | Libera o recurso; invalida todas as cópias do handle |

Copiar o handle cria um alias; `copy()` copia os pixels. Transformações devolvem handles independentes sem mudar o original. Feche cada um quando terminar. Erros: -2 handle inválido/fechado, -3 parâmetro/limite inválido, -5 erro de E/S, -6 falta de capacidade, -9 limite de recurso, -10 codec/dados inválidos. Criação inválida mantém o código de erro em `status()`. Dimensão máxima 4096, até 64 imagens ativas, 128 MiB de pixels RGBA residentes; dados codificados limitados a 80 MiB. A decodificação valida dimensões e limites do decoder antes de alocar pixels. A gravação codifica antes de substituir o conteúdo do arquivo; um erro de E/S não garante troca atômica. Serviços nativos não são uma sandbox: use apenas código confiável.

## Operações avançadas: edição estilo Jimp

Os métodos de edição devolvem imagens independentes. Assim dá para reutilizar etapas e trabalhar com vários handles, sem depender de uma imagem global. `set_pixel`, `fill` e `write_rgba` são exceções que alteram a própria imagem. Confira `valid()` e feche cada resultado intermediário quando terminar.

```mika
import { Image } from @image

func main() {
    original = Image::create(64,64,4278190335)
    logo = Image::create(12,12,4294967295)
    mask = Image::create(64,64,4294967295)
    softened = original.blur(3)
    tilted = softened.rotate(12.5)
    framed = tilted.contain(64,64)
    masked = framed.mask(mask)
    composed = masked.composite_with(logo,8,8,0.75)
    adjusted = composed.contrast(0.2)
    if adjusted.valid() {
        println(adjusted.save_webp("edited.webp"))
    }
    adjusted.close()
    composed.close()
    masked.close()
    framed.close()
    tilted.close()
    softened.close()
    mask.close()
    logo.close()
    original.close()
}
```

| Método | Operação e limites |
| --- | --- |
| `blur(radius)` | Desfoque box separável rápido, bordas estendidas, raio 0-64 pixels |
| `gaussian(sigma)` | Filtro gaussiano real, sigma 0.0-32.0 pixels |
| `rotate(degrees)` | Ângulo arbitrário horário, amplia tela, bilinear e fundo transparente |
| `rotate_with(degrees,filter,fill)` | Rotação filtro 0 vizinho próximo, 1 bilinear; fundo em RGBA |
| `mask(other)`, `mask_at(other,x,y)` | Multiplica alfa pela luminância BT.601 e alfa da máscara; origem (0,0) para mask |
| `mask_alpha(other)`, `mask_alpha_at(other,x,y)` | Multiplica alfa apenas pelo alfa da máscara |
| `composite(other,x,y)`, `composite_with(other,x,y,opacity)` | Composição source-over; opacidade padrão 1.0, intervalo 0.0-1.0 |
| `brightness(amount)`, `contrast(amount)` | Ajuste RGB de -1.0 a 1.0; zero neutro |
| `opacity(amount)` | Multiplica alfa, fator 0.0-1.0 |
| `sepia()`, `threshold(level)` | Matriz sépia RGB ou limiar binário de luminância 0-255 |
| `pixelate(block)` | Média de blocos ponderada pelo alfa, tamanho 1-256 |
| `sharpen(amount)` | Nitidez com quatro vizinhos e borda estendida, fator 0.0-4.0 |
| `tint(rgba,amount)` | Interpola RGB para a cor RGB informada, fator 0.0-1.0; preserva alfa original |
| `contain(width,height)`, `contain_with(width,height,filter,fill)` | Ajusta proporção dentro da tela solicitada; padrão Lanczos3 e fundo transparente centralizado |
| `cover(width,height)`, `cover_with(width,height,filter)` | Recorta proporcionalmente pelo centro e redimensiona; padrão Lanczos3 |

A rotação usa o centro da imagem, expande a tela e preserva cada byte em múltiplos de 90 graus. A interpolação dos demais ângulos e desfoques usa alfa pré-multiplicado para evitar franjas de cor transparente; o desfoque rápido arredonda cada passagem separável para precisão de byte. Resize filtrado também usa alfa pré-multiplicado; vizinho próximo preserva bytes exatos. Posições de composição e máscara podem ser negativas, são recortadas na região sobreposta e não alteram o exterior. Preto na máscara remove alfa; branco opaco preserva. `mask_alpha` ignora RGB. A composição usa alfa source-over real e opacidade definida. Brilho aproxima RGB de branco ou preto; contraste é centrado em 128. Operações de cor preservam alfa, exceto opacidade e máscara explícitas.

`contain` centraliza a imagem ajustada e compõe sobre o fundo escolhido. `cover` recorta pelo centro antes de redimensionar, evitando telas intermediárias gigantes quando as proporções diferem. Toda saída mantém os limites de 4096 pixels por dimensão e memória residente. Parâmetros float devem ser finitos; valores fora da faixa devolvem handle inválido sem alterar o original. O [exemplo avançado](../../examples/native/image_advanced.mika) verifica pixels, alfa, arquivos reais e rejeições na mesma API Image.

## Formatos adicionais

PNG e WebP lossless preservam RGBA; BMP grava V4 de 32 bits com alfa (outros leitores BMP podem ignorá-lo). JPEG descarta alfa e usa qualidade 1-100. GIF trata uma imagem estática de paleta: ao ler arquivo animado, só usa a primeira imagem; ao gravar, quantiza cor/transparência e não preserva animação. A classe não implementa timeline de animação, perfis de cor, orientação EXIF ou scripts de plugins arbitrários.

- `save_bmp(path)`, `save_webp(path)` (VP8L lossless), `save_gif(path)` (estático).
- `Image::open(path)` e `Image::decode(buffer)` reconhecem assinaturas reais PNG, JPEG, BMP, WebP, GIF, TIFF e QOI. Outros formatos devolvem -10.
- `encode(buffer,format)` usa 0 PNG, 1-100 qualidade JPEG, 101 BMP, 102 WebP lossless, 103 GIF estático. Erro de capacidade não modifica o Buffer.



## Configuração tipada dos codecs, metadados e SVG seguro

```mika
import { Image, ImageOptions, ImageInfo, PngFilter, JpegSampling } from @image
func main() {
    art = Image::render_svg("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"80\" height=\"40\"><rect width=\"40\" height=\"40\" fill=\"#2563eb\"/></svg>", 80, 40)
    if art.valid() {
        println(art.save_with("art.png", ImageOptions::png(9, PngFilter::paeth(), true)))
        println(art.save_with("art.jpg", ImageOptions::jpeg(90, true, JpegSampling::s420())))
        println(art.save_with("art.webp", ImageOptions::webp_lossless()))
        info = Image::inspect("art.png")
        if info.ok() {
            println(info.width())
            println(info.height())
            println(info.has_alpha())
            println(info.encoded_bytes())
        }
        art.close()
    }
}
```

| Opções tipadas | Comportamento real |
| --- | --- |
| `ImageOptions::png(level, filter, alpha)` | Compressão DEFLATE 0 (sem compressão), 1–9; filtros adaptive, none, sub, up, average e Paeth via `PngFilter`. true fornece RGBA, false descarta o alfa (sem composição). |
| `ImageOptions::jpeg(quality, progressive, sampling)` | Qualidade 1–100, baseline ou progressivo; `JpegSampling::s444()`, `s422()`, `s420()` selecionam subamostragem cromática real. JPEG descarta alfa; save_jpeg antigo mantém seu encoder original. |
| `ImageOptions::webp_lossless()` | VP8L RGBA sem perda. Qualidade WebP com perda **não está implementada** nesse encoder; não existe opção ignorada. |
| `ImageOptions::bmp()`, `gif()`, `tiff()`, `qoi()` | BMP RGBA, GIF estático quantizado, TIFF RGBA e QOI RGBA sem perda. Sem API de GIF animado ou TIFF multipáginas. |
| `image.save_with(path, options)` | Codifica antes de gravar; opções inválidas não truncam o destino existente. |
| `image.encode_with(buffer, options)` | Buffer da Astra; retorna bytes escritos e trunca apenas no sucesso. |
| `Image::convert(input, output, options)` | Abre um raster real, salva no codec escolhido e fecha a imagem temporária. Para geometria, use resize/crop/contain/cover antes. |
| `Image::inspect(path)` | Dimensões, formato, alfa, canais, bits por pixel, bytes codificados e tamanho dos metadados ICC/EXIF informados pelo decoder. |

`ImageInfo` fornece `ok()`, `status()`, `width()`, `height()`, `format()`, `has_alpha()`, `channel_count()`, `bits_per_pixel()`, `encoded_bytes()`, `icc_bytes()`, `exif_bytes()`. Compare o formato com `ImageFormatId::png()`, `jpeg()`, `webp()`, `bmp()`, `gif()`, `svg()`, `tiff()` ou `qoi()`. A inspeção valida dimensões sem materializar RGBA, com entrada limitada; os tamanhos ICC e EXIF dependem do decoder. Não interpreta orientação, não edita metadados e não converte perfis de cor. A recodificação descarta os metadados.

JPEG usa jpeg-encoder 0.7.1; os demais formatos raster usam image-rs 0.25.10. SVG usa resvg/usvg 0.51.0 sem os recursos padrão de imagens raster, texto, fontes do sistema e SVG compactado. `Image::render_svg(source,width,height)` e `Image::open_svg(path,width,height)` rasterizam um **subconjunto vetorial estático** (geometria, caminhos, preenchimentos, gradientes e clipping) em RGBA centralizado e transparente, preservando a proporção. Não executam navegador, script ou processo externo. Limites do XML: 256 KiB, 4.096 elementos, 48 níveis e 64 atributos por elemento; a saída obedece às dimensões existentes e ao limite adicional de 4.194.304 pixels SVG, no máximo três camadas isoladas aninhadas e 32 clip paths sem aninhamento. DTD, instruções de processamento, scripts, estilos, eventos, href/xlink externo, data URI, imagens externas, fontes/textos, foreignObject, filtros, masks, patterns, use e markers são rejeitados; ambos os resolvedores de recursos retornam vazio. Não é sandbox do sistema operacional nem interpreta SVG ativo arbitrário. `Image::open()` continua para raster; SVG exige render_svg/open_svg. Sem escrita SVG, DOM ou animações.

O escritor de codecs limita escrita e seek a 80 MiB antes de crescer o buffer, inclusive TIFF. O limite é da saída codificada; memória transitória do codec não é uma cota do processo. A API portátil de arquivos, opções e SVG usa o mesmo motor na VM, VM owned, JIT, AOT nativo hospedado e Rust gerado. Métodos de Buffer continuam exclusivos da Astra. O [exemplo de codecs](../../examples/native/image_codecs.mika) verifica arquivos reais, alfa, dimensões, conversão, opções inválidas e recusa de SVG externo.


## Buffers binários (Astra)

A VM Astra, VM owned, JIT opcional e AOT nativo com serviços oferecem também operações com [Buffer](native_services_buffer.md). O módulo Rust oferece a API de arquivo/pixel/transformação, sem os métodos Buffer do banco Astra.

```mika
import { Image } from @image
import { Buffer } from @buffer

func main() {
    raw = Buffer::from_bytes([255,0,0,255,0,0,255,255])
    image = Image::from_rgba(2,1,raw)
    png = Buffer::alloc(4096)
    println(image.encode(png,0))
    again = Image::decode(png)
    println(again.get_pixel(1,0))
    again.close()
    image.close()
    png.free()
    raw.free()
}
```

`from_rgba(width,height,data)` exige exatamente width*height*4 bytes em ordem de linhas. `decode(data)` decodifica PNG/JPEG/BMP/WebP/GIF/TIFF/QOI. `read_rgba(output,offset)` e `write_rgba(input,offset)` transferem o tamanho exato do Buffer no deslocamento em bytes da imagem; uma operação fora dos limites falha antes de modificar. `encode(output,format)` usa PNG no formato 0, JPEG com qualidade 1–100, retorna bytes escritos e ajusta o tamanho do Buffer apenas no sucesso. Sem capacidade, o Buffer fica intacto. O pool de Buffer é menor que o limite de imagem; use transferências em blocos ou grave diretamente em disco.

`open_fit(path,side)` abre uma foto de qualquer tamanho usual de câmera, girada como foi tirada e com no máximo `side` de largura e altura.

## Bitmap: pixels raster em memória

`Bitmap` é uma superfície mutável de pixels **RGBA8, top-down, alfa direto** (não pré-multiplicado). É diferente do arquivo **BMP**: BMP é um codec de disco; um Bitmap pode carregar ou gravar PNG, BMP, JPEG, WebP e os demais codecs raster suportados. O Bitmap interno tem quatro bytes por pixel, linhas contíguas sem padding e `stride() == width() * 4`. Os pixels compactados seguem `0xRRGGBBAA`.

```mika
import { Bitmap, BitmapFormat, Image, ImageOptions, PngFilter } from @image

func main() {
    canvas = Bitmap::transparent(320, 180)
    canvas.fill_rect(16, 16, 120, 80, 4278190335)
    stamp = Bitmap::new(24, 24, 65535)
    canvas.blit(stamp, 30, 30)
    println(canvas.stride())
    println(canvas.pixel_format() == BitmapFormat::rgba8())
    image = canvas.to_image()
    println(image.save_with("bitmap.png", ImageOptions::png(9, PngFilter::adaptive(), true)))
    stamp.close()
    canvas.close()
    image.close()
}
```

| API portátil | Comportamento |
| --- | --- |
| `Bitmap::new(width,height,rgba)`, `create(...)`, `transparent(width,height)` | Cria pixels preenchidos ou transparentes. |
| `Bitmap::open(path)` | Decodifica raster usando o mesmo motor de Image; não se limita a BMP. |
| `width()`, `height()`, `stride()`, `byte_length()`, `pixel_format()` | Dimensões, bytes por linha, bytes totais e formato RGBA8. |
| `get_pixel(x,y)`, `set_pixel(x,y,rgba)`, `fill(rgba)`, `fill_rect(x,y,w,h,rgba)` | Pixels 0-based e retângulos totalmente dentro da superfície; argumentos inválidos são rejeitados antes de modificar. |
| `blit(source,x,y)`, `blit_rect(source,sx,sy,w,h,dx,dy)`, `blit_image(image,x,y)` | Copiam os bytes RGBA, inclusive alfa, sem composição. Origem e destino devem caber integralmente; blits sobre o próprio Bitmap preservam corretamente as regiões sobrepostas. |
| `composite(other,x,y)`, `composite_with(other,x,y,opacity)` | Retornam novo Bitmap com composição source-over e recorte nas bordas, sem alterar o original. |
| `copy()`, `crop(x,y,w,h)`, `resize(w,h,filter)` | Retornam outro Bitmap independente. |
| `Bitmap::from_image(image)`, `Bitmap.to_image()`, `Image::from_bitmap(bitmap)`, `Image.to_bitmap()` | **Copiam pixels** em outro recurso independente; fechar um não invalida o outro. |
| `save_with(path,options)`, `save_png(path)`, `save_bmp(path)`, `save_webp(path)`, `save_jpeg(path,quality)` | Codificam arquivos reais; consulte as opções tipadas. |
| `status()`, `valid()`, `close()` | Status 0 quando válido; close invalida o token e suas cópias. |

Copiar a variável Bitmap (atribuição de token) cria um alias, não outra superfície. Para copiar pixels, use `copy()` ou uma conversão Image/Bitmap. Os dois tipos usam os mesmos limites: 4096 pixels por eixo, 128 MiB residentes agregados e 64 recursos vivos por execução. O padding do BMP codificado é independente do stride em memória. A API portátil está implementada na VM, VM owned, JIT, AOT hospedado e Rust gerado.

### Importação/exportação por Buffer (Astra)

```mika
import { Bitmap, BitmapFormat } from @image
import { Buffer } from @buffer

func main() {
    data = Buffer::from_bytes([0,0,255,128, 0,255,0,255, 0,0,0,0])
    bitmap = Bitmap::from_buffer(2,1,12,BitmapFormat::bgra8(),data)
    println(bitmap.get_pixel(0,0))
    output = Buffer::alloc(8)
    println(bitmap.read_pixels(output,8,BitmapFormat::rgba8()))
    bitmap.close()
    data.free()
    output.free()
}
```

Formatos de transferência: `BitmapFormat::rgba8()` (4 bytes/pixel), `bgra8()` (4), `rgb24()` (3, alfa torna-se 255 na importação), `gray8()` (1, luminância inteira (77R+150G+29B)/256, arredondada; alfa 255 na importação). `bytes_per_pixel(format)` retorna a quantidade ou -3 se inválido. O stride informado deve ser pelo menos largura × bytes/pixel; o comprimento necessário é stride × altura, verificado contra overflow e 80 MiB. As linhas são top-down; padding de entrada é ignorado, de saída é zerado.

`Bitmap::from_buffer(w,h,stride,format,input)` e `write_pixels(input,stride,format)` exigem exatamente o comprimento necessário. `read_pixels(output,stride,format)` exige capacidade suficiente, retorna o total de bytes incluindo padding, preserva bytes além desse total e não altera o tamanho do Buffer. Capacidade insuficiente retorna -6 sem escrita; layout/retângulo inválido retorna -3 sem alteração. `read_rgba(buffer,offset)` e `write_rgba(buffer,offset)` transferem partes da representação RGBA8 interna com verificação de limites. O pool Buffer da Astra é menor que o limite total de imagem; use transferências em partes ou o codec de arquivo para imagens grandes. Esses métodos de Buffer são exclusivos da Astra (VM/owned/JIT/AOT hospedado); a API portátil de pixels, retângulos e arquivos também funciona no Rust gerado.

[Exemplo portátil](../../examples/native/image_bitmap.mika) e [exemplo com Buffer](../../examples/native/image_bitmap_buffers.mika).


## ABI de baixo nível (Astra)

Estas funções recebem handles e offsets/tamanhos verificados do banco de bytes. Prefira a classe.

- `image_create(w,h,rgba)`, `image_width(handle)`, `image_height(handle)`, `image_length(handle)`, `image_status(handle)`, `image_close(handle)`
- `image_get_pixel(handle,x,y)`, `image_set_pixel(handle,x,y,rgba)`, `image_fill(handle,rgba)`, `image_copy(handle)`
- `image_resize(handle,w,h,filter)`, `image_crop(handle,descriptor)` (descritor = quatro i64 little-endian x,y,w,h), `image_transform(handle,op)` (0 horizontal, 1 vertical, 2/3/4 rotação 90/180/270, 5 cinza, 6 inversão)
- `image_open(path,length)`, `image_save(handle,path,length,format)`
- `image_from_rgba(w,h,data,length)`, `image_read_rgba(handle,offset,output,length)`, `image_write_rgba(handle,offset,input,length)`, `image_decode(input,length)`, `image_encode(handle,output,capacity,format)`

- `image_blur(handle,radius)`, `image_gaussian(handle,sigma_bits)`, `image_rotate(handle,degrees_bits,filter,fill)`
- `image_composite(handle,descriptor)` (other handle, x, y, opacity bits), `image_mask(handle,mask,x,y)`, `image_mask_alpha(handle,mask,x,y)`
- `image_brightness(handle,amount_bits)`, `image_contrast(handle,amount_bits)`, `image_opacity(handle,amount_bits)`, `image_sepia(handle)`, `image_threshold(handle,level)`, `image_pixelate(handle,block)`, `image_sharpen(handle,amount_bits)`, `image_tint(handle,rgba,amount_bits)`
- `image_contain(handle,descriptor)` (width, height, filter, fill), `image_cover(handle,width,height,filter)`

Os argumentos bits são padrões IEEE f64 em i64; descritores têm quatro i64 little-endian.

## Desempenho

O motor de imagem usa código Rust compilado compartilhado entre os backends e filtros reais image-rs. O desfoque box usa somas deslizantes em dois passes O(pixels), sem custo proporcional ao raio por pixel. O gaussiano é mais caro; use blur quando preferir rapidez. O código nativo do programa atravessa a ABI uma vez por operação em bloco; prefira redimensionar, recortar, preencher e transferir blocos em vez de chamadas por pixel em grandes imagens. Ainda não há ganho medido desta biblioteca contra outra implementação; compare dimensões, filtro, formato de entrada/saída e tempo reais antes de afirmar superioridade.

### Ajustes de tonalidade e extração de canais

As operações criam uma imagem independente: pixels e handle da imagem original
não mudam. Estes quatro métodos estão no SDK nativo; o playground WebAssembly atual não os expõe. Usam o motor nativo de imagem compartilhado pelo AOT com serviços,
VM, VM com ownership, JIT e backend Rust gerado. Valide o novo handle e feche-o
quando terminar.

| Método | Comportamento |
| --- | --- |
| `image.gamma(gamma)` | Valor finito de 0,1–10,0; mapeia RGB com `round(255 * (canal / 255)^(1/gamma))`. Valores acima de 1 clareiam tons médios. |
| `image.levels(low,high)` | Limites inteiros de 0–255, low < high. Mapeia linearmente o intervalo para 0–255, saturando valores externos. |
| `image.channel(channel)` | 0 vermelho, 1 verde, 2 azul, 3 alfa, 4 luma; retorna imagem cinza opaca para inspeção. |
| `image.equalize_rgb()` | Equalização do histograma de cada canal; canais constantes permanecem iguais, e valores RGB de pixels transparentes participam. |

Gamma, levels e equalização preservam exatamente o canal alfa. Gamma e levels
pré-calculam tabelas de 256 entradas; equalização usa três histogramas e tabelas
limitadas, seguidos por uma passagem linear nos pixels. Não há cálculos
transcendentais a cada pixel nem alocações repetidas do tamanho da imagem.
Os limites existentes de recursos continuam válidos. Argumentos inválidos
retornam status negativo, sem imagem parcialmente processada.

```mika
import { Image } from @image
func main() {
    source = Image::open("input.png")
    if !source.valid() { return }
    corrected = source.gamma(1.4)
    if corrected.valid() {
        println(corrected.save_png("corrected.png"))
        _close = corrected.close()
    }
    _close = source.close()
}
```

O [exemplo de conformidade de imagem e PDF](../../examples/native/image_pdf_advanced.mika)
contém verificações exatas dos pixels e das operações vetoriais do documento.
