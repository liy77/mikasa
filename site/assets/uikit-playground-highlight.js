export function highlightSource(source){
  const parts=[],pattern=/\/\/[^\r\n]*|\/\*[\s\S]*?(?:\*\/|$)|"(?:[^"\\\r\n]|\\.)*(?:"|$)|@[A-Za-z_][\w]*|\b(?:import|from|func|mut|true|false)\b|\b(?:Window|main|new)\b|\b\d+(?:\.\d+)?\b|\b[A-Za-z_][\w]*(?=\s*\()/g;
  let i=0;
  for(const match of source.slice(0,16384).matchAll(pattern)){
    const s=match[0],at=match.index;
    if(at>i)parts.push(['plain',source.slice(i,at)]);
    const cls=s.startsWith('/')?'comment':s.startsWith('"')?'string':s.startsWith('@')?'module':/^\d/.test(s)?'number':/^(import|from|func|mut|true|false)$/.test(s)?'keyword':'method';
    parts.push([cls,s]);i=at+s.length;
  }
  parts.push(['plain',source.slice(i,16384)]);
  return parts;
}
