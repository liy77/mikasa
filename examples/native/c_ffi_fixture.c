// Scalar-only C fixture for @c examples. No runtime or pointers; includes test state.
#if defined(_WIN32)
#define EXPORT __declspec(dllexport)
#if defined(MIKA_FIXTURE_NO_CRT)
// MSVC-compatible compiler marker when linking the standalone test DLL with /NOENTRY.
int _fltused = 0;
#endif
#else
#define EXPORT __attribute__((visibility("default")))
#endif
EXPORT int mika_i32_0(void) { return 42; }
EXPORT int mika_i32_1(int a) { return a; }
EXPORT int mika_i32_2(int a,int b) { return a + b; }
EXPORT int mika_i32_3(int a,int b,int c) { return a + b + c; }
EXPORT long long mika_i64_0(void) { return 42; }
EXPORT long long mika_i64_1(long long a) { return a; }
EXPORT long long mika_i64_2(long long a,long long b) { return a + b; }
EXPORT long long mika_i64_3(long long a,long long b,long long c) { return a + b + c; }
EXPORT float mika_f32_0(void) { return 42.0; }
EXPORT float mika_f32_1(float a) { return a; }
EXPORT float mika_f32_2(float a,float b) { return a + b; }
EXPORT float mika_f32_3(float a,float b,float c) { return a + b + c; }
EXPORT double mika_f64_0(void) { return 42.0; }
EXPORT double mika_f64_1(double a) { return a; }
EXPORT double mika_f64_2(double a,double b) { return a + b; }
EXPORT double mika_f64_3(double a,double b,double c) { return a + b + c; }
// A stateful C export proves that declarative dynamic links retain the library.
EXPORT int mika_state_step(int value) { static int state = 0; state += value; return state; }
// State changes are serialized by the shared registry in this example.
static int mixed_state = 0;
EXPORT void mika_void_reset(void) { mixed_state = 0; }
EXPORT void mika_void_set(int value) { mixed_state = value; }
EXPORT int mika_void_get(void) { return mixed_state; }
EXPORT double mika_f64_i32(double value,int offset) { return value + offset; }
EXPORT double mika_i32_f64(int offset,double value) { return offset - value; }
