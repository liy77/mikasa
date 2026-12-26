package dev.mikasa.gallery

import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import java.io.File
import java.util.concurrent.CompletableFuture
import java.util.concurrent.atomic.AtomicReference

// Construct once per Activity in onCreate, before STARTED.
class MikasaGallery(private val activity: ComponentActivity) : DefaultLifecycleObserver {
    private external fun register()
    private val pending = AtomicReference<CompletableFuture<ByteArray>?>(null)
    private val launcher = activity.registerForActivityResult(PickVisualMedia()) { uri ->
        val request = pending.get() ?: return@registerForActivityResult
        if (uri == null) {
            request.complete(byteArrayOf())
            return@registerForActivityResult
        }
        Thread {
            var temp: File? = null
            try {
                val resolver = activity.contentResolver
                val source = resolver.openInputStream(uri) ?: error("Image unavailable")
                source.use { input ->
                    val file = File.createTempFile("mikasa-", ".img", activity.cacheDir)
                    temp = file
                    file.outputStream().use { input.copyTo(it) }
                    if (!request.complete(file.absolutePath.toByteArray())) file.delete()
                }
            } catch (e: Exception) {
                temp?.delete()
                request.completeExceptionally(e)
            }
        }.start()
    }

    init {
        activity.lifecycle.addObserver(this)
        register()
    }

    override fun onDestroy(owner: LifecycleOwner) {
        pending.getAndSet(null)?.complete(byteArrayOf())
    }

    fun pick(): ByteArray {
        check(Looper.myLooper() != Looper.getMainLooper())
        val result = CompletableFuture<ByteArray>()
        check(pending.compareAndSet(null, result))
        try {
            activity.runOnUiThread {
                try {
                    if (activity.isDestroyed || activity.isFinishing) result.complete(byteArrayOf())
                    else launcher.launch(PickVisualMediaRequest(PickVisualMedia.ImageOnly))
                } catch (e: Exception) { result.completeExceptionally(e) }
            }
            return result.get()
        } catch (e: java.util.concurrent.ExecutionException) {
            throw e.cause ?: e
        } finally {
            pending.compareAndSet(result, null)
        }
    }
}
