# @xml library: native documents

[English](en/native-xml-documents.md) · [Português (Brasil)](pt-br/native-xml-documents.md)

XML uses quick-xml. Exactly one root is required; element nodes are objects with name (lexical QName), attributes (object of string values) and children (ordered array of elements and text). Mixed content is retained; adjacent text and CDATA are coalesced, predefined and numeric character references decoded. DTDs, external/unknown entities and processing instructions are rejected; no external resolver is used. Comments and the optional UTF-8 XML 1.0 declaration are discarded, and names use the ASCII QName profile; namespace prefixes/declarations are lexical, not schema-validated. This is a tree API, not XPath. Use path /attributes/id or /children/0/children/0. Serialization escapes text/attributes and validates the tree shape.

[Shared API, complete signatures and limits](native-formats.md).

## Example

```mika
import { xml_doc_parse_text, doc_query_text, doc_scalar, doc_close } from @xml
import { stdout_write, stdout_flush } from @io

func main() {
    doc = xml_doc_parse_text(0,"<root id=\"a&amp;b\"><child>hello</child></root>")
    if doc > 0 {
        attr = doc_query_text(doc,1024,"/attributes/id")
        if attr > 0 {
            n = doc_scalar(attr,2048,64)
            if n >= 0 { stdout_write(2048,n); stdout_flush() }
            doc_close(attr)
        }
        doc_close(doc)
    }
}
```
