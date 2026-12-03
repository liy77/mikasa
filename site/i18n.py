"""UI + curated page copy for Mikasa docs (en / pt / ja)."""

from __future__ import annotations

LANGS = ("en", "pt", "ja")
LANG_LABELS = {"en": "English", "pt": "Português", "ja": "日本語"}

# html lang attribute
HTML_LANG = {"en": "en", "pt": "pt-BR", "ja": "ja"}


def t(lang: str, key: str) -> str:
    return UI[lang][key]


UI = {
    "en": {
        "nav_home": "Home",
        "nav_install": "Install",
        "nav_language": "Language",
        "nav_astra": "Astra",
        "nav_stdlib": "Stdlib",
        "nav_mui": "MUI",
        "nav_examples": "Examples",
        "guides": "Guides",
        "stdlib": "Stdlib",
        "overview": "Overview",
        "footer": "Mikasa · docs from README, guides, and std/*.mika",
        "hero_eyebrow": "language · transpile · astra",
        "hero_title": "Documentation",
        "hero_lead": "Modern syntax that transpiles to Rust — plus the Astra interpreter for script-speed iteration. One AST, two engines.",
        "hero_install": "Install",
        "hero_stdlib": "Stdlib · {n} functions",
        "map_eyebrow": "map",
        "map_title": "Two paths, one language",
        "mikasa_blurb": "Transpiles `.mika` → Rust → `cargo`. Production, real borrow-checking, native speed.",
        "astra_blurb": "Runs instantly. Portable `.ast` artifacts, sibling `.rs` as wasm, check via rustc+Miri.",
        "explore_eyebrow": "explore",
        "explore_title": "What’s here",
        "card_stdlib": "Stdlib",
        "card_stdlib_p": "{n} modules in `std/*.mika` — mika, fs, http, json, ws…",
        "card_mui": "MocidaUI",
        "card_mui_p": "`.mui` / `.mika` docs with `view` — native UI.",
        "card_examples": "Examples",
        "card_examples_p": "{n} demos in `examples/mikasa` — loops, match, wasm, actors…",
        "chip_ref": "reference",
        "chip_guide": "guide",
        "chip_code": "code",
        "lang_link": "language →",
        "astra_link": "astra →",
        "module": "module",
        "functions": "functions",
        "filter_fns": "Filter functions…",
        "examples_title": "Examples",
        "examples_lead": "Demos in `examples/mikasa/`. Run with:",
        "stdlib_title": "Stdlib",
        "stdlib_lead": "Modules in `std/*.mika` — single source for the `mikasa` transpiler and `astra` interpreter. Import with `import { … } from mika` (legacy alias `cstd`) or by module name (`json`, `fs`, …).",
        "tech_en_note": "Technical guide kept in English; UI follows your language.",
        "docs_title": "Docs",
    },
    "pt": {
        "nav_home": "Home",
        "nav_install": "Install",
        "nav_language": "Linguagem",
        "nav_astra": "Astra",
        "nav_stdlib": "Stdlib",
        "nav_mui": "MUI",
        "nav_examples": "Examples",
        "guides": "Guias",
        "stdlib": "Stdlib",
        "overview": "Visão geral",
        "footer": "Mikasa · docs gerados de README, guias e std/*.mika",
        "hero_eyebrow": "linguagem · transpile · astra",
        "hero_title": "Documentação",
        "hero_lead": "Sintaxe moderna que transpila para Rust — e o interpretador Astra para iterar na velocidade de um script. Uma AST, dois motores.",
        "hero_install": "Instalar",
        "hero_stdlib": "Stdlib · {n} funções",
        "map_eyebrow": "mapa",
        "map_title": "Dois caminhos, um idioma",
        "mikasa_blurb": "Transpila `.mika` → Rust → `cargo`. Produção, borrow-check real, performance nativa.",
        "astra_blurb": "Interpreta na hora. Artefatos `.ast` portáveis, wasm de siblings `.rs`, check via rustc+Miri.",
        "explore_eyebrow": "explorar",
        "explore_title": "O que tem aqui",
        "card_stdlib": "Stdlib",
        "card_stdlib_p": "{n} módulos em `std/*.mika` — mika, fs, http, json, ws…",
        "card_mui": "MocidaUI",
        "card_mui_p": "Documentos `.mui` / `.mika` com `view` — UI nativa.",
        "card_examples": "Examples",
        "card_examples_p": "{n} demos em `examples/mikasa` — loops, match, wasm, actors…",
        "chip_ref": "referência",
        "chip_guide": "guia",
        "chip_code": "código",
        "lang_link": "linguagem →",
        "astra_link": "astra →",
        "module": "módulo",
        "functions": "funções",
        "filter_fns": "Filtrar funções…",
        "examples_title": "Examples",
        "examples_lead": "Demos em `examples/mikasa/`. Rode com:",
        "stdlib_title": "Stdlib",
        "stdlib_lead": "Módulos em `std/*.mika` — fonte única para o transpiler `mikasa` e o interpretador `astra`. Importe com `import { … } from mika` (alias legado `cstd`) ou pelo nome do módulo (`json`, `fs`, …).",
        "tech_en_note": "Guia técnico mantido em inglês; a interface segue o seu idioma.",
        "docs_title": "Docs",
    },
    "ja": {
        "nav_home": "ホーム",
        "nav_install": "インストール",
        "nav_language": "言語",
        "nav_astra": "Astra",
        "nav_stdlib": "標準ライブラリ",
        "nav_mui": "MUI",
        "nav_examples": "サンプル",
        "guides": "ガイド",
        "stdlib": "標準ライブラリ",
        "overview": "概要",
        "footer": "Mikasa · README / ガイド / std/*.mika から生成",
        "hero_eyebrow": "language · transpile · astra",
        "hero_title": "ドキュメント",
        "hero_lead": "Rust にトランスパイルするモダンな構文と、スクリプト並みの速さで回せる Astra インタプリタ。ひとつの AST、ふたつのエンジン。",
        "hero_install": "インストール",
        "hero_stdlib": "標準ライブラリ · {n} 関数",
        "map_eyebrow": "マップ",
        "map_title": "ふたつの道、ひとつの言語",
        "mikasa_blurb": "`.mika` → Rust → `cargo`。本番向け、本物の借用検査、ネイティブ速度。",
        "astra_blurb": "即時実行。持ち運び可能な `.ast`、兄弟 `.rs` の wasm、rustc+Miri による check。",
        "explore_eyebrow": "探索",
        "explore_title": "ここにあるもの",
        "card_stdlib": "標準ライブラリ",
        "card_stdlib_p": "`std/*.mika` の {n} モジュール — mika, fs, http, json, ws…",
        "card_mui": "MocidaUI",
        "card_mui_p": "`view` 付きの `.mui` / `.mika` — ネイティブ UI。",
        "card_examples": "サンプル",
        "card_examples_p": "`examples/mikasa` の {n} デモ — loops, match, wasm, actors…",
        "chip_ref": "リファレンス",
        "chip_guide": "ガイド",
        "chip_code": "コード",
        "lang_link": "言語 →",
        "astra_link": "astra →",
        "module": "モジュール",
        "functions": "関数",
        "filter_fns": "関数を絞り込み…",
        "examples_title": "サンプル",
        "examples_lead": "`examples/mikasa/` のデモ。実行例:",
        "stdlib_title": "標準ライブラリ",
        "stdlib_lead": "`std/*.mika` — `mikasa` と `astra` の単一ソース。`import { … } from mika`（旧別名 `cstd`）またはモジュール名で import。",
        "tech_en_note": "技術ガイド本文は英語のままです。UI はブラウザ言語に合わせています。",
        "docs_title": "Docs",
    },
}

LANGUAGE_MD = {
    "en": """# Mikasa language

Mikasa transpiles to Rust. The syntax brings interpolation, optional chaining,
ternaries, and modern `loop` / `match` / closure forms — with Rust performance
and ecosystem underneath.

## Hello

```mika
import { trim } from mika

func main() {
    mut name = trim("  Ada  ")
    println("Your name is $name")
}
```

```sh
mikasa run ./main.mika
astra run ./main.mika
```

## Classes

```mika
class Greeter {
    name: string

    Greeter(name: string) {
        self.name = name
    }

    void hello(self) {
        println("Hello, ${self.name}!")
    }
}

func main() {
    Greeter::new("Brian").hello()
}
```

## Loops, match, optional, ternary

```mika
mut count = 0
loop {
    count++
    if count == 3 { break }
}

mut age = user?.age
mut grade = score >= 9 ? "A" : "B"

mut kind = match n {
    0 => 0,
    1 | 2 | 3 => 1,
    n if n < 0 => -1,
    _ => 2
}
```

## CLI `mikasa`

| Command | Effect |
| --- | --- |
| `mikasa run [file]` | Transpile + cargo run (default `./main.mika`) |
| `mikasa build [path]` | Compile only |
| `mikasa vm run file` | Same Astra engine via mikasa CLI |
| `mikasa update` | Install GitHub nightly |

| Flag | Description |
| --- | --- |
| `-i` / `--input` | File or directory |
| `-o` / `--output` | Output directory |
| `-t` / `--target` | Cross-compile |
| `-c` / `--compile` | Compile without run |
| `--clean` | Clean output |
| `-V` / `--verbose` | Verbose |
| `-v` / `--version` | Version |

## Extensions

| | Recommended | Legacy |
| --- | --- | --- |
| Source | `.mika` | `.crs` |
| Astra bytecode | `.ast` | `.loy` |
| Library | `.mklib` | — |
| Package | `.mipkg` | — |

A `.mika` with `view` / `App()` is a MocidaUI document.
""",
    "pt": """# Linguagem Mikasa

Mikasa transpila para Rust. A sintaxe traz interpolação, optional chaining,
ternários e formas modernas de `loop` / `match` / closures — com a
performance e o ecossistema Rust por baixo.

## Hello

```mika
import { trim } from mika

func main() {
    mut name = trim("  Ada  ")
    println("Your name is $name")
}
```

```sh
mikasa run ./main.mika
astra run ./main.mika
```

## Classes

```mika
class Greeter {
    name: string

    Greeter(name: string) {
        self.name = name
    }

    void hello(self) {
        println("Hello, ${self.name}!")
    }
}

func main() {
    Greeter::new("Brian").hello()
}
```

## Loops, match, optional, ternary

```mika
mut count = 0
loop {
    count++
    if count == 3 { break }
}

mut age = user?.age
mut grade = score >= 9 ? "A" : "B"

mut kind = match n {
    0 => 0,
    1 | 2 | 3 => 1,
    n if n < 0 => -1,
    _ => 2
}
```

## CLI `mikasa`

| Comando | Efeito |
| --- | --- |
| `mikasa run [file]` | Transpile + cargo run (default `./main.mika`) |
| `mikasa build [path]` | Só compila |
| `mikasa vm run file` | Mesmo motor Astra via CLI mikasa |
| `mikasa update` | Instala nightly do GitHub |

| Flag | Descrição |
| --- | --- |
| `-i` / `--input` | Arquivo ou diretório |
| `-o` / `--output` | Diretório de saída |
| `-t` / `--target` | Cross-compile |
| `-c` / `--compile` | Compile sem run |
| `--clean` | Limpa output |
| `-V` / `--verbose` | Verbose |
| `-v` / `--version` | Versão |

## Extensões

| | Recomendado | Legacy |
| --- | --- | --- |
| Source | `.mika` | `.crs` |
| Bytecode Astra | `.ast` | `.loy` |
| Library | `.mklib` | — |
| Package | `.mipkg` | — |

`.mika` com `view` / `App()` é documento MocidaUI.
""",
    "ja": """# Mikasa 言語

Mikasa は Rust にトランスパイルします。補間、optional chaining、三項演算子、
モダンな `loop` / `match` / クロージャを備えつつ、Rust の性能とエコシステムを活かします。

## Hello

```mika
import { trim } from mika

func main() {
    mut name = trim("  Ada  ")
    println("Your name is $name")
}
```

```sh
mikasa run ./main.mika
astra run ./main.mika
```

## クラス

```mika
class Greeter {
    name: string

    Greeter(name: string) {
        self.name = name
    }

    void hello(self) {
        println("Hello, ${self.name}!")
    }
}

func main() {
    Greeter::new("Brian").hello()
}
```

## ループ、match、optional、三項演算

```mika
mut count = 0
loop {
    count++
    if count == 3 { break }
}

mut age = user?.age
mut grade = score >= 9 ? "A" : "B"

mut kind = match n {
    0 => 0,
    1 | 2 | 3 => 1,
    n if n < 0 => -1,
    _ => 2
}
```

## CLI `mikasa`

| コマンド | 効果 |
| --- | --- |
| `mikasa run [file]` | トランスパイル + cargo run（既定 `./main.mika`） |
| `mikasa build [path]` | コンパイルのみ |
| `mikasa vm run file` | mikasa CLI 経由の Astra |
| `mikasa update` | GitHub nightly を導入 |

| フラグ | 説明 |
| --- | --- |
| `-i` / `--input` | ファイルまたはディレクトリ |
| `-o` / `--output` | 出力ディレクトリ |
| `-t` / `--target` | クロスコンパイル |
| `-c` / `--compile` | 実行なしでコンパイル |
| `--clean` | 出力を掃除 |
| `-V` / `--verbose` | 詳細ログ |
| `-v` / `--version` | バージョン |

## 拡張子

| | 推奨 | 旧 |
| --- | --- | --- |
| Source | `.mika` | `.crs` |
| Astra bytecode | `.ast` | `.loy` |
| Library | `.mklib` | — |
| Package | `.mipkg` | — |

`view` / `App()` のある `.mika` は MocidaUI ドキュメントです。
""",
}

ASTRA_MD = {
    "en": """# Astra

Astra (binary `astra`) interprets `.mika` with no compile step and builds
portable `.ast` artifacts.

<p class="center"><img src="../assets/astra-logo.png" width="160" alt="Astra"></p>

## Commands

```sh
astra run file.mika            # instant — no compile
astra build file.mika          # portable .ast
astra run app.ast              # run artifact
astra check file.mika          # rustc + Miri
mikasa vm run file.mika        # same engine
```

## `.ast` artifacts

Magic `ASTRABC\\0` + bincode AST (+ embedded wasm in v2). Sibling `.rs` files
compile to wasm32 once (cache in `~/.astra/cache`) and ship inside the artifact.

## Imports

| `import { x } from …` | Resolution |
| --- | --- |
| `fs`, `time`, `url`, `net`, `ws`, `json`, `crypto`, `http` | Native / stdlib |
| `mika` / `cstd` | From `std/cstd.mika` |
| sibling `.mika` | Parse + merge |
| sibling `.rs` | wasm via wasmi |

## Values

`Int` / `Float` / `Bool` / `Str` / `Unit` / `Vec` / `Tuple` / `Struct` /
`Enum` / `Closure`. Arithmetic is **checked** — overflow becomes `RuntimeError`.

## Rust interop

```mika
import { fib } from math   // math.rs sibling

func main() {
    println("${fib(10)}")
}
```

Current ABI: scalars (`i64`/`i32`/`bool`/`f64`). Strings/Vec/structs next.
""",
    "pt": """# Astra

Astra (binary `astra`) interpreta `.mika` sem compile e gera artefatos
portáveis `.ast`.

<p class="center"><img src="../assets/astra-logo.png" width="160" alt="Astra"></p>

## Comandos

```sh
astra run file.mika            # instant — sem compile
astra build file.mika          # .ast portátil
astra run app.ast              # roda o artefato
astra check file.mika          # rustc + Miri
mikasa vm run file.mika        # mesmo motor
```

## Artefatos `.ast`

Magic `ASTRABC\\0` + AST em bincode (+ wasm na v2). Sibling `.rs` viram
wasm32 uma vez (cache em `~/.astra/cache`) e entram no artefato.

## Imports

| `import { x } from …` | Resolução |
| --- | --- |
| `fs`, `time`, `url`, `net`, `ws`, `json`, `crypto`, `http` | Nativo / stdlib |
| `mika` / `cstd` | De `std/cstd.mika` |
| sibling `.mika` | Parse + merge |
| sibling `.rs` | wasm via wasmi |

## Valores

`Int` / `Float` / `Bool` / `Str` / `Unit` / `Vec` / `Tuple` / `Struct` /
`Enum` / `Closure`. Aritmética **checked** — overflow vira `RuntimeError`.

## Interop Rust

```mika
import { fib } from math   // math.rs sibling

func main() {
    println("${fib(10)}")
}
```

ABI atual: escalares (`i64`/`i32`/`bool`/`f64`). Strings/Vec/structs = próxima fase.
""",
    "ja": """# Astra

Astra（バイナリ `astra`）はコンパイルなしで `.mika` を解釈し、持ち運び可能な
`.ast` を作ります。

<p class="center"><img src="../assets/astra-logo.png" width="160" alt="Astra"></p>

## コマンド

```sh
astra run file.mika            # 即時 — コンパイルなし
astra build file.mika          # ポータブル .ast
astra run app.ast              # 成果物を実行
astra check file.mika          # rustc + Miri
mikasa vm run file.mika        # 同じエンジン
```

## `.ast` 成果物

マジック `ASTRABC\\0` + bincode の AST（v2 では wasm 埋め込み）。兄弟 `.rs` は
一度 wasm32 にコンパイル（`~/.astra/cache`）され成果物に入ります。

## import

| `import { x } from …` | 解決 |
| --- | --- |
| `fs`, `time`, `url`, `net`, `ws`, `json`, `crypto`, `http` | ネイティブ / stdlib |
| `mika` / `cstd` | `std/cstd.mika` |
| 兄弟 `.mika` | パース + マージ |
| 兄弟 `.rs` | wasmi 経由の wasm |

## 値

`Int` / `Float` / `Bool` / `Str` / `Unit` / `Vec` / `Tuple` / `Struct` /
`Enum` / `Closure`。算術は **checked** — オーバーフローは `RuntimeError`。

## Rust 連携

```mika
import { fib } from math   // math.rs sibling

func main() {
    println("${fib(10)}")
}
```

現状の ABI: スカラー（`i64`/`i32`/`bool`/`f64`）。String/Vec/struct は次の段階。
""",
}
