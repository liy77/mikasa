import PhotosUI
import UniformTypeIdentifiers

// Install on the main thread. The Mikasa service runs on a worker.
@available(iOS 14, *)
final class MikasaGallery: NSObject, PHPickerViewControllerDelegate {
    static let shared = MikasaGallery()
    private weak var presenter: UIViewController?
    private var completion: ((Result<URL?, Error>) -> Void)?

    func install(on host: UIViewController) {
        precondition(Thread.isMainThread)
        presenter = host
        _ = mikasa_register_image_picker(pickMikasaPhoto)
    }

    func present(_ finish: @escaping (Result<URL?, Error>) -> Void) {
        guard let host = presenter, host.viewIfLoaded?.window != nil,
              host.presentedViewController == nil, completion == nil else {
            finish(.failure(CocoaError(.userCancelled)))
            return
        }
        var configuration = PHPickerConfiguration()
        configuration.filter = .images
        configuration.selectionLimit = 1
        let picker = PHPickerViewController(configuration: configuration)
        picker.delegate = self
        // All exits go through didFinishPicking, including Cancel.
        picker.isModalInPresentation = true
        completion = finish
        host.present(picker, animated: true)
    }

    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true)
        guard let finish = completion else { return }
        completion = nil
        guard let provider = results.first?.itemProvider else {
            finish(.success(nil))
            return
        }
        provider.loadFileRepresentation(forTypeIdentifier: UTType.image.identifier) { url, error in
            guard let url = url else {
                finish(.failure(error ?? CocoaError(.fileReadUnknown)))
                return
            }
            do {
                let dest = FileManager.default.temporaryDirectory
                    .appendingPathComponent(UUID().uuidString)
                    .appendingPathExtension(url.pathExtension)
                try FileManager.default.copyItem(at: url, to: dest)
                finish(.success(dest))
            } catch { finish(.failure(error)) }
        }
    }
}

@available(iOS 14, *)
private func pickMikasaPhoto(_ output: UnsafeMutablePointer<UInt8>?, _ capacity: Int) -> Int32 {
    guard !Thread.isMainThread, let output = output else { return -5 }
    let done = DispatchSemaphore(value: 0)
    var result: Int32 = -5
    DispatchQueue.main.async {
        MikasaGallery.shared.present { selection in
            defer { done.signal() }
            switch selection {
            case .success(nil): result = 0
            case .success(.some(let url)):
                let bytes = Array(url.path.utf8)
                guard bytes.count <= capacity else { result = -6; return }
                bytes.withUnsafeBufferPointer { buffer in
                    if let start = buffer.baseAddress { output.update(from: start, count: buffer.count) }
                }
                result = Int32(bytes.count)
            case .failure(let error):
                let code = (error as NSError).code
                result = code == NSFileReadNoPermissionError ? -13 : -5
            }
        }
    }
    done.wait()
    return result
}
