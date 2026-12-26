#include "../gallery.h"
#include <jni.h>
#include <mutex>

static JavaVM *vm;
static std::mutex lock;
static jweak activityPicker;

static int32_t pick(uint8_t *out, size_t capacity) {
    JNIEnv *env = nullptr;
    bool attached = vm->GetEnv(reinterpret_cast<void **>(&env), JNI_VERSION_1_6) == JNI_EDETACHED;
    if (attached && vm->AttachCurrentThread(&env, nullptr) != JNI_OK) return -5;
    if (!env) return -5;
    int32_t status = -5;
    if (env->PushLocalFrame(8) == JNI_OK) {
        jobject picker;
        {
            std::lock_guard<std::mutex> guard(lock);
            picker = env->NewLocalRef(activityPicker);
        }
        if (picker) {
            jclass cls = env->GetObjectClass(picker);
            jmethodID method = cls ? env->GetMethodID(cls, "pick", "()[B") : nullptr;
            auto bytes = method ? static_cast<jbyteArray>(env->CallObjectMethod(picker, method)) : nullptr;
            if (env->ExceptionCheck()) {
                jthrowable error = env->ExceptionOccurred();
                env->ExceptionClear();
                jclass denied = env->FindClass("java/lang/SecurityException");
                if (denied && env->IsInstanceOf(error, denied)) status = -13;
            } else if (bytes) {
                jsize size = env->GetArrayLength(bytes);
                if (static_cast<size_t>(size) > capacity) status = -6;
                else {
                    env->GetByteArrayRegion(bytes, 0, size, reinterpret_cast<jbyte *>(out));
                    status = size;
                }
            }
        } else status = -8;
        env->PopLocalFrame(nullptr);
    }
    if (env->ExceptionCheck()) {
        env->ExceptionClear();
        status = -5;
    }
    if (attached) vm->DetachCurrentThread();
    return status;
}

extern "C" JNIEXPORT void JNICALL
Java_dev_mikasa_gallery_MikasaGallery_register(JNIEnv *env, jobject picker) {
    std::lock_guard<std::mutex> guard(lock);
    if (!vm && env->GetJavaVM(&vm) != JNI_OK) return;
    jweak next = env->NewWeakGlobalRef(picker);
    if (!next) return;
    if (activityPicker) env->DeleteWeakGlobalRef(activityPicker);
    activityPicker = next;
    mikasa_register_image_picker(pick);
}
