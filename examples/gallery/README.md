# System image picker

Run `mikasa run --services examples/gallery/pick.mika` on a graphical desktop. The call waits for a selection. Never run the embedded VM on a mobile UI thread. Keep the UI dispatch loop running.

## Embedding

Build the host with the service-enabled astra-vm runtime. Link the adapter and the exported `mikasa_register_image_picker` symbol into the same process and runtime instance. Register once at startup. The callback must live for the process lifetime. It writes at most capacity UTF-8 bytes without a terminator and returns their count. Zero means cancel. The adapters are host integration examples and require platform SDKs.

- **iOS 14+**. Import gallery.h from your Swift bridging header, include ios/Gallery.swift and call `MikasaGallery.shared.install(on: self)` on the main thread from a visible UIViewController. Update the presenter when it changes. PHPicker provides the chosen image without requesting full Photos authorization.
- **macOS 11+**. Include macos/Gallery.swift with the same bridging header and call `installGallery()`. Enable User Selected File (Read Only) in App Sandbox (`com.apple.security.files.user-selected.read-only`). NSOpenPanel scopes access to the chosen file. The command-line fallback uses osascript outside the sandbox.
- **Android API 24+**. Include android/MikasaGallery.kt, AndroidX Activity 1.7+ and Lifecycle, and link android/gallery.cpp into your JNI library. Call `System.loadLibrary` before constructing `MikasaGallery(this)` in ComponentActivity.onCreate. Keep a strong reference for the activity lifetime. Preserve JNI names in R8 with `-keep class dev.mikasa.gallery.MikasaGallery { *; }`. PickVisualMedia falls back to the system document chooser. No READ_MEDIA_IMAGES or storage-wide permission is required. Destroying the activity cancels a pending selection.

The Swift and Kotlin adapters return temporary copies. Delete only your app's copies after processing. Desktop command-line pickers return the original path. Never delete it as cache. Validate image data and size before decoding.
