# @system platform classes

[English](en/system-platform-classes.md) · [Português (Brasil)](pt-br/system-platform-classes.md).

Static `System`, `Win32`, `MacOS`, `IOS`, `Android`, `Linux` expose
read-only checks through the native service broker. Wrong-platform
operations report -11; text conveniences return empty on error and their
Into methods preserve the numeric status. Consult the localized guides
for signatures, units and execution profile limitations.

```mika
import { System, Win32, Linux } from @system
func main() {
    println(System::page_size())
    if System::is_linux() {
        println(Linux::effective_uid())
    }
    if Win32::supported() {
        println(Win32::allocation_granularity())
    }
}
```
