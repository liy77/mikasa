// Small build-time lexer for documentation examples, not a compiler parser.
// Every emitted token is source text; only fixed CSS classes become markup.
const entities = new Map([
  ['amp', '&'], ['lt', '<'], ['gt', '>'], ['quot', '"'], ['apos', "'"], ['nbsp', '\u00a0'],
]);
const escapes = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;', '\r': '&#13;' };
const escapeHtml = source => source.replace(/[&<>"'\r]/g, character => escapes[character]);
const decodeHtml = source => source.replace(/&(#(?:x[0-9a-f]+|[0-9]+)|[a-z][a-z\d]*);/gi, (_, name) => {
  if (entities.has(name)) return entities.get(name);
  if (name[0] === '#') {
    const hex = name[1].toLowerCase() === 'x';
    const point = Number.parseInt(name.slice(hex ? 2 : 1), hex ? 16 : 10);
    if (point > 0 && point <= 0x10ffff && !(point >= 0xd800 && point <= 0xdfff)
        && !(point >= 0x80 && point <= 0x9f)) return String.fromCodePoint(point);
  }
  throw new Error(`Unsupported character reference &${name}; in a code block; use a literal character or escape the ampersand.`);
});
const words = source => new Set(source.split(' '));
const mikasaKeywords = words('func let mut const comptime comptime_const comptime_assert return import from as pub public if else guard defer for in while loop repeat continue break match struct enum class interface extends implements override virtual final abstract impl trait type use view and or not static self unsafe async await extern dyn ref move where yield crate super mod own macro test assert auto requires ensures ghost invariant');
const rustKeywords = words('fn let mut const static pub impl trait struct enum use mod crate self super return if else for in while loop break continue match move async await dyn where as ref type unsafe extern');
const types = words('int bool float double str string char void auto i8 i16 i32 i64 i128 isize u8 u16 u32 u64 u128 usize f32 f64 String Vec Option Result Self');
const constants = words('true false null none None Some Ok Err');
const typeName = /^[A-Z][A-Za-z0-9_]*$/;
const shellKeywords = words('if then elif else fi for in do done while until case esac function export set unset local return exit');
const shellTools = words('astra mikasa cargo git rustup gh');
const shellSubcommands = words('run build check test watch vm fmt init cache install clone add fetch pull push status tag target auth');
const languages = words('mikasa rust shell toml json text');
const identifier = /[\p{ID_Start}_][\p{ID_Continue}]*/uy;
const number = /(?:0x[\da-fA-F_]+|0b[01_]+|0o[0-7_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+\-]?\d[\d_]*)?)(?:[iu](?:8|16|32|64|128|size)|f(?:32|64))?/y;
const lifetime = /'[a-zA-Z_][\w]*/y;
const rawRust = /(?:br|cr|r)(#{0,255})"/y;
const attribute = /#\[[a-zA-Z_][\w]*/y;
const shellWord = /(?:\\[^\r\n]|[^\s"'\x60$;|&<>])+/y;
const shellFlag = /^-{1,2}[a-zA-Z][\w-]*(?:=.*)?$/;
const shellPath = /[/\\]|\.(?:mika|mui|ast|rs|toml|kson|wasm|exe|mjs|txt)$/i;
const mikasaStringVariable = /[A-Za-z_][A-Za-z0-9_]*/y;
const shellVariable = /\$\{[^}\r\n]*\}|\$[a-zA-Z_][\w]*|\$[\d?#!$@*\-]/y;
const operator = /(?:=>|->|::|\.\.=|\.\.|&&|\|\||[-+*/%!=<>&|^]=|[+\-*/%=!<>])/y;
const call = /[ \t]*(?:!(?=[ \t]*[({\[])|(?=\())/y;
const colon = /[ \t\n\r]*:/y;
const equals = /[ \t]*=/y;
const tomlProperty = /[a-zA-Z_][\w.-]*(?=[ \t]*(?:=|\]))/y;

function at(pattern, source, offset) {
  pattern.lastIndex = offset;
  return pattern.exec(source);
}
const lineEnd = (source, start) => {
  const end = source.indexOf('\n', start);
  return end === -1 ? source.length : end;
};

function quotedEnd(source, start, delimiter, escapes = true) {
  for (let i = start + delimiter.length; i < source.length; i++) {
    if (escapes && source[i] === '\\') i++;
    else if (source.startsWith(delimiter, i)) return i + delimiter.length;
  }
  return source.length;
}

function blockCommentEnd(source, start, nested) {
  let depth = 1;
  for (let i = start + 2; i < source.length - 1; i++) {
    if (source.startsWith('*/', i)) {
      if (--depth === 0) return i + 2;
      i++;
    } else if (nested && source.startsWith('/*', i)) {
      depth++;
      i++;
    }
  }
  return source.length;
}

function highlightShell(source, emit) {
  let command = true;
  let subcommand = false;
  for (let i = 0; i < source.length;) {
    const c = source[i];
    let token;
    if (c === '\n' || ';|&'.includes(c)) {
      command = true;
      subcommand = false;
      i = emit(c === '\n' ? '' : 'operator', i + 1);
    } else if (source.startsWith('\\\n', i)) {
      i = emit('', i + 2);
    } else if (/\s/.test(c)) {
      i = emit('', i + 1);
    } else if (c === '#') {
      i = emit('comment', lineEnd(source, i));
    } else if (c === '"' || c === "'" || c === '`') {
      i = emit('string', quotedEnd(source, i, c, c !== "'"));
      command = false;
      subcommand = false;
    } else if ((token = at(shellVariable, source, i))) {
      i = emit('property', i + token[0].length);
      command = false;
      subcommand = false;
    } else if ((token = at(shellWord, source, i))) {
      const value = token[0];
      const isAssignment = command && /^[a-zA-Z_][\w]*=/.test(value);
      const kind = shellKeywords.has(value) || (subcommand && shellSubcommands.has(value)) ? 'keyword'
        : shellFlag.test(value) ? 'property'
        : isAssignment ? 'property' : command ? 'function'
          : /^\d+(?:\.\d+)?$/.test(value) ? 'number'
            : shellPath.test(value) ? 'string' : '';
      i = emit(kind, i + value.length);
      subcommand = command && shellTools.has(value);
      if (!isAssignment) command = ['then', 'elif', 'else', 'do'].includes(value);
    } else {
      i = emit(c === '<' || c === '>' ? 'operator' : '', i + 1);
    }
  }
}

// A double-quoted Mikasa string alternates literal text and expression
// contexts. Keep an explicit stack rather than a regexp or recursion so
// nested braces, strings, comments and interpolations retain their tokens.
// Every transition emits the original source slice; escapes stay verbatim.
function mikasaStringSegment(source, start, emit, contexts) {
  for (let i = start; i < source.length; i++) {
    if (source[i] === '\\') {
      // Inside an expression, an inner quotation may be written as \"
      // in the surrounding string. A run of 1, 5, ... backslashes before
      // its quote ends that inner string; 3, 7, ... represent an escaped
      // quote within it. Ordinary strings still consume escapes in pairs.
      if (contexts.at(-1).escapedDelimiter) {
        let after = i + 1;
        while (source[after] === '\\') after++;
        if (source[after] === '"' && (after - i) % 2 === 1) {
          if ((after - i) % 4 === 1) {
            contexts.pop();
            return emit('string', after + 1);
          }
          i = after;
          continue;
        }
        // Skip the whole run once (odd runs also escape the next character).
        i = (after - i) % 2 === 1 ? after : after - 1;
        continue;
      }
      // Consuming escaped characters in pairs handles both \$ and even
      // runs of backslashes before a real interpolation.
      i++;
    } else if (source[i] === '"') {
      contexts.pop();
      return emit('string', i + 1);
    } else if (source.startsWith('${', i)) {
      emit('string', i);
      contexts.push({ kind: 'expression', braces: 1 });
      return emit('operator', i + 2);
    } else if (source[i] === '$') {
      // Mikasa also supports bare $name interpolation (ASCII identifiers).
      const name = at(mikasaStringVariable, source, i + 1);
      if (name) {
        emit('string', i);
        emit('operator', i + 1);
        return emit('variable', i + 1 + name[0].length);
      }
    }
  }
  contexts.pop();
  return emit('string', source.length);
}

function highlightSource(source, language, emit) {
  const config = language === 'toml';
  const json = language === 'json';
  const rust = language === 'rust';
  const mikasa = language === 'mikasa';
  const code = mikasa || rust;
  const contexts = [];
  const keyword = rust ? rustKeywords : mikasaKeywords;
  for (let i = 0; i < source.length;) {
    const c = source[i];
    let token;
    const context = contexts.at(-1);
    if (context?.kind === 'string') {
      i = mikasaStringSegment(source, i, emit, contexts);
      continue;
    }
    const inInterpolation = context?.kind === 'expression';
    // Only braces in expression code affect depth, never braces inside
    // quoted strings, character literals or comments (handled as a token).
    if (inInterpolation && c === '{') {
      context.braces++;
      i = emit('', i + 1);
      continue;
    }
    if (inInterpolation && c === '}') {
      if (--context.braces === 0) {
        contexts.pop();
        i = emit('operator', i + 1);
      } else {
        i = emit('', i + 1);
      }
      continue;
    }
    // Put comments and strings first so their contents are not lexed as code.
    if ((code && source.startsWith('//', i)) || (config && c === '#')) {
      i = emit('comment', lineEnd(source, i));
    } else if (code && source.startsWith('/*', i)) {
      i = emit('comment', blockCommentEnd(source, i, rust));
    } else if (language === 'mikasa' && (token = at(/(?:@[A-Za-z_]\w*|\$\$?[A-Za-z_]\w*)/y, source, i))) {
      i = emit('property', i + token[0].length);
    } else if (code && (token = at(attribute, source, i))) {
      i = emit('keyword', i + token[0].length);
    } else if (rust && (token = at(rawRust, source, i))) {
      const closing = '"' + token[1];
      const end = source.indexOf(closing, i + token[0].length);
      i = emit('string', end === -1 ? source.length : end + closing.length);
    } else if ((rust || mikasa) && c === "'" && (token = at(lifetime, source, i))
        && source[i + token[0].length] !== "'") {
      // 'a and 'static are lifetimes, not unterminated character literals.
      i = emit('constant', i + token[0].length);
    } else if (inInterpolation && source.startsWith('\\"', i)) {
      contexts.push({ kind: 'string', escapedDelimiter: true });
      i = emit('string', i + 2);
    } else if (mikasa && c === '"') {
      contexts.push({ kind: 'string' });
      i = emit('string', i + 1);
    } else if (c === '"' || (!json && c === "'")
        || (rust && (c === 'b' || c === 'c') && /['"]/.test(source[i + 1] || ''))) {
      const start = c === 'b' || c === 'c' ? i + 1 : i;
      const quote = source[start];
      const delimiter = config && source.startsWith(quote.repeat(3), start) ? quote.repeat(3) : quote;
      const end = quotedEnd(source, start, delimiter, !config || quote !== "'");
      i = emit(((json && at(colon, source, end)) || (config && at(equals, source, end)))
        ? 'property' : 'string', end);
    } else if ((token = at(number, source, i))) {
      i = emit('number', i + token[0].length);
    } else if (config && (token = at(tomlProperty, source, i))) {
      i = emit('property', i + token[0].length);
    } else if ((token = at(identifier, source, i))) {
      const end = i + token[0].length;
      const value = token[0];
      let kind = '';
      if (constants.has(value) && (code || /^(true|false|null)$/.test(value))) kind = 'constant';
      else if (code && keyword.has(value)) kind = 'keyword';
      else if (code && (types.has(value) || typeName.test(value))) kind = 'type';
      else if (code && at(call, source, end)) kind = 'function';
      else if (inInterpolation) kind = 'variable';
      i = emit(kind, end);
    } else if (code && (token = at(operator, source, i))) {
      i = emit('operator', i + token[0].length);
    } else {
      i = emit('', i + 1);
    }
  }
}

export function highlight(source, language) {
  if (!languages.has(language)) throw new Error(`Unknown code language "${language}". Use mikasa, rust, shell, toml, json or text.`);
  if (language === 'text') return escapeHtml(source);
  const result = [];
  let from = 0;
  let to = 0;
  let active = '';
  function flush() {
    if (from === to) return;
    const text = escapeHtml(source.slice(from, to));
    result.push(active ? `<span class="tok-${active}">${text}</span>` : text);
  }
  function emit(kind, end) {
    if (kind !== active) {
      flush();
      from = to;
      active = kind;
    }
    to = end;
    return end;
  }
  if (language === 'shell') highlightShell(source, emit);
  else highlightSource(source, language, emit);
  flush();
  return result.join('');
}

// Documentation authors write plain HTML text inside each code block with
// data-lang. Build output (not source files) receives deterministic token spans.
export function renderDocumentationCode(html, { requireLanguage = true } = {}) {
  const blocks = [...html.matchAll(/(<pre\b(?:[^>"']|"[^"]*"|'[^']*')*>)([\s\S]*?)(<\/pre\s*>)/gi)];
  const opening = [...html.matchAll(/<pre\b/gi)].length;
  if (blocks.length !== opening) throw new Error('Unclosed or nested documentation <pre> element.');
  let next = 0;
  const result = [];
  for (const block of blocks) {
    const match = /^(\s*<code\b((?:[^>"']|"[^"]*"|'[^']*')*)>)([\s\S]*?)(<\/code\s*>\s*)$/i.exec(block[2]);
    if (!match) throw new Error('Expected one <code data-lang="…"> element inside documentation <pre>.');
    const [, start, attrs, source, end] = match;
    const language = /(?:^|\s)data-lang=(["'])([a-z]+)\1(?:\s|$)/.exec(attrs)?.[2];
    if (!language) {
      if (!requireLanguage) {
        result.push(html.slice(next, block.index + block[0].length));
        next = block.index + block[0].length;
        continue;
      }
      throw new Error('Missing or malformed data-lang on a documentation code block.');
    }
    if (source.includes('<')) throw new Error('Escape < in documentation code blocks as &lt;.');
    const content = highlight(decodeHtml(source.replace(/\r\n?/g, '\n')), language);
    result.push(html.slice(next, block.index), block[1], start, content, end, block[3]);
    next = block.index + block[0].length;
  }
  return result.join('') + html.slice(next);
}
