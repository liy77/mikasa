/*
 * Real Node-API addon fixture. The host runtime supplies all napi_* symbols.
 * No V8, node-addon-api package, npm dependencies, or emulated API.
 *
 * The counter belongs to the addon registration, not a global singleton.
 * Each exported callback uses Node-API's callback-data pointer and the
 * environment cleanup hook frees the allocation when the runtime exits.
 */
#define NAPI_VERSION 3
#include <node_api.h>
#include <stdint.h>
#include <stdlib.h>

#if defined(_WIN32) && defined(_MSC_VER)
/*
 * Standard delay-load boundary: resolve the import-library name node.exe to
 * the current embedding runtime. This lets Node and Bun supply their genuine
 * Node-API exports without a hard-coded executable pathname.
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <delayimp.h>
#include <string.h>

static FARPROC WINAPI resolve_napi_host(unsigned event, PDelayLoadInfo info) {
    if (event != dliNotePreLoadLibrary || _stricmp(info->szDll, "node.exe") != 0) {
        return NULL;
    }
    HMODULE host = GetModuleHandleW(L"libnode.dll");
    if (host == NULL) {
        host = GetModuleHandleW(NULL);
    }
    return (FARPROC)host;
}
const PfnDliHook __pfnDliNotifyHook2 = resolve_napi_host;
#endif

typedef struct fixture_state {
    int32_t counter;
} fixture_state;

static napi_value fail(napi_env env, const char *message) {
    (void)napi_throw_error(env, "MIKASA_FIXTURE_NAPI", message);
    return NULL;
}
static napi_value type_fail(napi_env env, const char *message) {
    (void)napi_throw_type_error(env, "MIKASA_FIXTURE_TYPE", message);
    return NULL;
}
static napi_value range_fail(napi_env env, const char *message) {
    (void)napi_throw_range_error(env, "MIKASA_FIXTURE_RANGE", message);
    return NULL;
}

/* napi_get_value_int32 alone truncates; verify the exact JS Number first. */
static int get_i32(napi_env env, napi_value value, int32_t *out) {
    double n = 0.0;
    if (napi_get_value_double(env, value, &n) != napi_ok) {
        (void)type_fail(env, "expected an integer Number");
        return 0;
    }
    if (!(n >= (double)INT32_MIN && n <= (double)INT32_MAX) || n != (double)(int32_t)n) {
        (void)range_fail(env, "expected an exact signed 32-bit integer");
        return 0;
    }
    *out = (int32_t)n;
    return 1;
}

static napi_value number(napi_env env, int32_t value) {
    napi_value result = NULL;
    if (napi_create_int32(env, value, &result) != napi_ok) {
        return fail(env, "napi_create_int32 failed");
    }
    return result;
}

static int checked_add(int32_t a, int32_t b, int32_t *out) {
    int64_t sum = (int64_t)a + (int64_t)b;
    if (sum < INT32_MIN || sum > INT32_MAX) {
        return 0;
    }
    *out = (int32_t)sum;
    return 1;
}

static napi_value NAPI_CDECL add(napi_env env, napi_callback_info info) {
    size_t argc = 3;
    napi_value argv[3];
    int32_t a, b, sum;
    if (napi_get_cb_info(env, info, &argc, argv, NULL, NULL) != napi_ok) {
        return fail(env, "napi_get_cb_info failed");
    }
    if (argc != 2) {
        return type_fail(env, "add(a, b) requires exactly two arguments");
    }
    if (!get_i32(env, argv[0], &a) || !get_i32(env, argv[1], &b)) {
        return NULL;
    }
    if (!checked_add(a, b, &sum)) {
        return range_fail(env, "signed 32-bit addition overflow");
    }
    return number(env, sum);
}

static napi_value NAPI_CDECL increment(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value argv[2];
    void *data = NULL;
    int32_t delta, next;
    if (napi_get_cb_info(env, info, &argc, argv, NULL, &data) != napi_ok || data == NULL) {
        return fail(env, "napi_get_cb_info failed");
    }
    if (argc != 1) {
        return type_fail(env, "increment(delta) requires exactly one argument");
    }
    if (!get_i32(env, argv[0], &delta)) {
        return NULL;
    }
    fixture_state *state = (fixture_state *)data;
    if (!checked_add(state->counter, delta, &next)) {
        return range_fail(env, "counter overflow");
    }
    /* Preserve state if result construction fails. */
    napi_value result = number(env, next);
    if (result != NULL) {
        state->counter = next;
    }
    return result;
}

static napi_value NAPI_CDECL current(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value argv[1];
    void *data = NULL;
    if (napi_get_cb_info(env, info, &argc, argv, NULL, &data) != napi_ok || data == NULL) {
        return fail(env, "napi_get_cb_info failed");
    }
    if (argc != 0) {
        return type_fail(env, "current() takes no arguments");
    }
    return number(env, ((fixture_state *)data)->counter);
}

static napi_value NAPI_CDECL reset(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value argv[1];
    void *data = NULL;
    if (napi_get_cb_info(env, info, &argc, argv, NULL, &data) != napi_ok || data == NULL) {
        return fail(env, "napi_get_cb_info failed");
    }
    if (argc != 0) {
        return type_fail(env, "reset() takes no arguments");
    }
    napi_value result = number(env, 0);
    if (result != NULL) {
        ((fixture_state *)data)->counter = 0;
    }
    return result;
}

static void NAPI_CDECL cleanup(void *data) {
    free(data);
}

static int expose(napi_env env, napi_value exports, const char *name,
                  napi_callback callback, fixture_state *state) {
    napi_value fn = NULL;
    return napi_create_function(env, name, NAPI_AUTO_LENGTH, callback, state, &fn) == napi_ok &&
           napi_set_named_property(env, exports, name, fn) == napi_ok;
}

NAPI_MODULE_INIT() {
    fixture_state *state = (fixture_state *)calloc(1, sizeof(fixture_state));
    if (state == NULL) {
        return fail(env, "allocation failed");
    }
    if (napi_add_env_cleanup_hook(env, cleanup, state) != napi_ok) {
        free(state);
        return fail(env, "could not register environment cleanup");
    }
    napi_value version = number(env, NAPI_VERSION);
    if (version == NULL ||
        napi_set_named_property(env, exports, "abiVersion", version) != napi_ok ||
        !expose(env, exports, "add", add, state) ||
        !expose(env, exports, "increment", increment, state) ||
        !expose(env, exports, "current", current, state) ||
        !expose(env, exports, "reset", reset, state)) {
        return fail(env, "could not register addon exports");
    }
    return exports;
}
