import AppKit
import UniformTypeIdentifiers

// Register before launching the Mikasa worker. For App Sandbox enable
// com.apple.security.files.user-selected.read-only.
@available(macOS 11, *)
func installGallery() {
    _ = mikasa_register_image_picker(pickImage)
}

@available(macOS 11, *)
private func pickImage(_ output: UnsafeMutablePointer<UInt8>?, _ capacity: Int) -> Int32 {
    guard let output = output else { return -1 }
    let choose = { () -> Int32 in
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK, let url = panel.url else { return 0 }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let dest = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
            .appendingPathExtension(url.pathExtension)
        let bytes = Array(dest.path.utf8)
        guard bytes.count <= capacity else { return -6 }
        do {
            try FileManager.default.copyItem(at: url, to: dest)
        } catch {
            return (error as NSError).code == NSFileReadNoPermissionError ? -13 : -5
        }
        bytes.withUnsafeBufferPointer { buffer in
            if let start = buffer.baseAddress { output.update(from: start, count: buffer.count) }
        }
        return Int32(bytes.count)
    }
    return Thread.isMainThread ? choose() : DispatchQueue.main.sync(execute: choose)
}
