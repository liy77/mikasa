# @xml library: native documents

[English](en/native-xml-documents.md) · [Português (Brasil)](pt-br/native-xml-documents.md)

XML uses quick-xml. Exactly one root is required; element nodes are objects with name (lexical QName), attributes (object of string values) and children (ordered array of elements and text). Mixed content is retained; adjacent text and CDATA are coalesced, predefined and numeric character references decoded. DTDs, external/unknown entities and processing instructions are rejected; no external resolver is used. Comments and the optional UTF-8 XML 1.0 declaration are discarded, and names use the ASCII QName profile; namespace prefixes/declarations are lexical, not schema-validated. This is a tree API, not XPath. Use path /attributes/id or /children/0/children/0. Serialization escapes text/attributes and validates the tree shape.

[Shared API, complete signatures and limits](native-formats.md).

## Example with managed classes

Read the decoded attribute into a managed Buffer. Expected output: a&b.

```mika
import { Document } from @xml
import { Buffer } from @buffer

func main() {
    doc = Document::parse_xml("<root id=\"a&amp;b\"><child>hello</child></root>")
    if doc.valid() {
        attr = doc.get("/attributes/id")
        if attr.valid() {
            data = Buffer::alloc(64)
            if attr.text(data) >= 0 { println(data.to_string()) }
            data.free()
            attr.close()
        }
        doc.close()
    }
}
```

Runnable file: [document_xml_class.mika](../examples/native/document_xml_class.mika).
