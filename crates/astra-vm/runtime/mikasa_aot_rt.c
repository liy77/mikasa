/*
 * Support library for Mikasa programs compiled to an arm64 object file.
 *
 * Link this file with the object and call mikasa_run() from the thread that should run
 * the program. Generated code keeps text as a pointer to UTF-8 bytes, with their count in
 * the eight bytes before and a zero after, and floats as their bits in an integer.
 *
 * One thread runs Mikasa code at a time. Other threads talk to it through C.
 */
#if !defined(__APPLE__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE
#endif
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <math.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#if defined(__APPLE__)
#include <TargetConditionals.h>
#include <crt_externs.h>
#endif

#define KIB 1024
#define MIB (1024 * KIB)

int mikasa_run(void);

extern int64_t mikasa_main(void);
/* Bytes of the arena in use, and the position below which text was put into a value. */
extern int64_t mikasa_text_state[2];
/* The lowest stack address a Mikasa function may reach. */
extern uint64_t mikasa_stack_limit;

/* ---- leaving the program */

static void say(int fd, const char *bytes, size_t size) {
    while (size > 0) {
        ssize_t n = write(fd, bytes, size);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) {
#if defined(__APPLE__) && TARGET_OS_IPHONE
            return; /* an app may have no standard output */
#else
            _exit(2);
#endif
        }
        bytes += n;
        size -= (size_t)n;
    }
}

_Noreturn static void stop(const char *reason) {
    say(2, "astra: ", 7);
    say(2, reason, strlen(reason));
    say(2, "\n", 1);
#if defined(__APPLE__) && TARGET_OS_IPHONE
    abort(); /* leaves a crash report, which is how a phone says what happened */
#else
    _exit(1);
#endif
}

_Noreturn void mikasa_rt_arithmetic(void) { stop("integer overflow or division by zero"); }
int64_t mikasa_rt_int_abs(int64_t value) {
    if (value == INT64_MIN) mikasa_rt_arithmetic();
    return value < 0 ? -value : value;
}
_Noreturn void mikasa_rt_deep(void) { stop("native stack budget exceeded"); }

_Noreturn void mikasa_rt_contract(const char *function) {
    char reason[512];
    snprintf(reason, sizeof reason, "a contract of `%s` does not hold", function);
    stop(reason);
}

_Noreturn void mikasa_rt_exit(int64_t status) { _exit((int)status); }

/* ---- text */

#define TEXT_CAPACITY (16 * MIB)

static _Alignas(16) char text_arena[TEXT_CAPACITY];

static int64_t text_size(const char *text) {
    int64_t size;
    memcpy(&size, text - 8, 8);
    return size;
}

/* A record for `size` bytes, or NULL when the arena is full. */
static char *text_record(int64_t size) {
    int64_t used = mikasa_text_state[0];
    if (size > TEXT_CAPACITY) return NULL;
    int64_t whole = (8 + size + 1 + 7) & ~(int64_t)7;
    if (whole > TEXT_CAPACITY - used) return NULL;
    char *text = text_arena + used + 8;
    memcpy(text - 8, &size, 8);
    text[size] = 0;
    mikasa_text_state[0] = used + whole;
    return text;
}

static char *text_new(int64_t size) {
    char *text = text_record(size);
    if (!text) stop("native UTF-8 arena exceeds 16 MiB");
    return text;
}

static const struct { int64_t size; char bytes[8]; } no_text;

const char *mikasa_rt_text_join(const char *a, const char *b) {
    int64_t left = text_size(a), right = text_size(b);
    char *text = text_new(left + right);
    memcpy(text, a, (size_t)left);
    memcpy(text + left, b, (size_t)right);
    return text;
}

int64_t mikasa_rt_text_equal(const char *a, const char *b) {
    int64_t size = text_size(a);
    return a == b || (size == text_size(b) && memcmp(a, b, (size_t)size) == 0);
}

static int text_boundary(const char *text, int64_t size, int64_t at) {
    return at == size || ((unsigned char)text[at] & 0xc0) != 0x80;
}

const char *mikasa_rt_text_cut(const char *from, int64_t start, int64_t end) {
    int64_t size = text_size(from);
    if (start < 0 || end < start || end > size ||
        !text_boundary(from, size, start) || !text_boundary(from, size, end))
        stop("invalid internal UTF-8 slice");
    char *text = text_new(end - start);
    memcpy(text, from + start, (size_t)(end - start));
    return text;
}

const char *mikasa_rt_text_slice(const char *from, int64_t start, int64_t end) {
    if (start >= 0 && end >= start && end - start > 65536) stop("invalid internal UTF-8 slice");
    return mikasa_rt_text_cut(from, start, end);
}

/* Length of the valid UTF-8 sequence at `s`, or zero. */
static int64_t utf8_step(const unsigned char *s, int64_t left) {
    unsigned char a = s[0];
    int64_t size = a < 0x80 ? 1 : a >= 0xc2 && a < 0xe0 ? 2 : (a & 0xf0) == 0xe0 ? 3
                 : a >= 0xf0 && a < 0xf5 ? 4 : 0;
    if (size == 0 || size > left) return 0;
    for (int64_t i = 1; i < size; i++)
        if ((s[i] & 0xc0) != 0x80) return 0;
    if ((a == 0xe0 && s[1] < 0xa0) || (a == 0xed && s[1] >= 0xa0) ||
        (a == 0xf0 && s[1] < 0x90) || (a == 0xf4 && s[1] >= 0x90))
        return 0;
    return size;
}

static int utf8_valid(const char *bytes, int64_t size) {
    for (int64_t at = 0; at < size;) {
        int64_t step = utf8_step((const unsigned char *)bytes + at, size - at);
        if (step == 0) return 0;
        at += step;
    }
    return 1;
}

/* Copies what a C function returned. NULL is empty text; bytes that are not UTF-8 become
 * question marks, because Mikasa text is always valid. */
const char *mikasa_rt_text_from_c(const char *from) {
    if (!from || !*from) return no_text.bytes;
    int64_t size = (int64_t)strlen(from);
    char *text = text_new(size);
    memcpy(text, from, (size_t)size);
    for (int64_t at = 0; at < size;) {
        int64_t step = utf8_step((const unsigned char *)text + at, size - at);
        if (step == 0) {
            text[at] = '?';
            step = 1;
        }
        at += step;
    }
    return text;
}

/* ---- numbers */

static double wide(int64_t bits) {
    double x;
    memcpy(&x, &bits, 8);
    return x;
}

static float narrow(int64_t bits) {
    float x;
    memcpy(&x, &bits, 4);
    return x;
}

static int64_t wide_bits(double x) {
    int64_t bits;
    memcpy(&bits, &x, 8);
    return x != x ? 0x7ff8000000000000 : bits;
}

static int64_t narrow_bits(float x) {
    uint32_t bits;
    memcpy(&bits, &x, 4);
    return x != x ? 0x7fc00000 : bits;
}

int64_t mikasa_rt_rem64(int64_t a, int64_t b) { return wide_bits(fmod(wide(a), wide(b))); }
int64_t mikasa_rt_rem32(int64_t a, int64_t b) { return narrow_bits(fmodf(narrow(a), narrow(b))); }

#define FLOAT(name, value)                                                                  \
    int64_t mikasa_rt_##name##64(int64_t bits) {                                            \
        double x = wide(bits);                                                              \
        return wide_bits(value);                                                            \
    }                                                                                       \
    int64_t mikasa_rt_##name##32(int64_t bits) {                                            \
        double x = narrow(bits);                                                            \
        return narrow_bits((float)(value));                                                 \
    }
#define TEST(name, value)                                                                   \
    int64_t mikasa_rt_##name##64(int64_t bits) {                                            \
        double x = wide(bits);                                                              \
        return value;                                                                       \
    }                                                                                       \
    int64_t mikasa_rt_##name##32(int64_t bits) {                                            \
        double x = narrow(bits);                                                            \
        return value;                                                                       \
    }

FLOAT(abs, fabs(x))
FLOAT(sqrt, sqrt(x))
FLOAT(recip, 1.0 / x)
FLOAT(floor, floor(x))
FLOAT(ceil, ceil(x))
FLOAT(round, round(x))
FLOAT(trunc, trunc(x))
FLOAT(sin, sin(x))
FLOAT(cos, cos(x))
FLOAT(atan, atan(x))
FLOAT(log2, log2(x))
FLOAT(ln, log(x))
FLOAT(log10, log10(x))
FLOAT(exp2, exp2(x))
FLOAT(exp, exp(x))
TEST(is_nan, x != x)
TEST(is_infinite, fabs(x) == INFINITY)
TEST(is_finite, fabs(x) < INFINITY)

/* ---- output */

static void write_float(int fd, double x) {
    char out[1500];
    if (x != x) {
        say(fd, "NaN", 3);
    } else if (fabs(x) == INFINITY) {
        say(fd, x < 0 ? "-inf" : "inf", x < 0 ? 4 : 3);
    } else {
        /* Every digit of the value, which is what the other native targets print. */
        int size = snprintf(out, sizeof out, "%.1074f", x);
        while (out[size - 1] == '0') size--;
        if (out[size - 1] == '.') size--;
        say(fd, out, (size_t)size);
    }
}

void mikasa_rt_write(int64_t fd, int64_t kind, int64_t value) {
    char out[32];
    switch (kind) {
    case 0:
        say((int)fd, out, (size_t)snprintf(out, sizeof out, "%lld", (long long)value));
        break;
    case 1: say((int)fd, value ? "true" : "false", value ? 4 : 5); break;
    case 2: say((int)fd, (const char *)value, (size_t)text_size((const char *)value)); break;
    case 3: say((int)fd, "()", 2); break;
    case 4: write_float((int)fd, wide(value)); break;
    default: write_float((int)fd, narrow(value)); break;
    }
}

/* ---- vectors
 * The same storage and limits as the VM's `native_ir/vector/host.rs`. A program holds a key
 * with a generation, never a pointer; zero is a vector that has nothing yet. */

enum {
    NEW_INT, NEW_BOOL, LEN, IS_EMPTY, PUSH, GET, SET, POP, POP_UNWRAP, DROP, CLEAR, TRUNCATE,
    SWAP_REMOVE, NEW_VEC_INT, NEW_VEC_BOOL, NESTED_PUSH, CHILD_GET, CHILD_LEN, NESTED_SET,
    NESTED_POP, NESTED_TAKE, NESTED_SWAP, NESTED_CLEAR, NESTED_TRUNCATE, NESTED_DROP
};

#define PAGE 4096
#define MAX_VECTOR (256 * (int64_t)MIB)
#define MAX_HEAP (768 * (int64_t)MIB)

typedef struct {
    int64_t *values; /* NULL when the slot is free */
    int64_t len, bytes, parent;
    uint32_t generation, next_free;
    int nested;
} Vector;

static Vector *vectors;
static uint32_t vector_slots, vector_room, vector_free; /* `vector_free` is index + 1 */
static int64_t vector_bytes;

static const char OUT_OF_BOUNDS[] = "vector index out of bounds";
static const char TOO_MUCH[] = "vector allocation limit exceeded";
static const char NO_MEMORY[] = "vector allocation failed";

static Vector *vector_at(int64_t key) {
    uint32_t position = (uint32_t)key;
    if (position == 0 || position > vector_slots) stop("invalid vector handle");
    Vector *v = &vectors[position - 1];
    if (!v->values || v->generation != (uint32_t)((uint64_t)key >> 32)) stop("stale vector handle");
    return v;
}

static int64_t vector_capacity(int64_t bytes) { return (bytes - 16) / 8; }

static int64_t vector_push(int64_t key, int64_t value, int nested) {
    Vector *v;
    if (key == 0) {
        if (vector_bytes + PAGE > MAX_HEAP) stop(TOO_MUCH);
        uint32_t position = vector_free;
        if (position != 0) {
            vector_free = vectors[position - 1].next_free;
        } else {
            if (vector_slots == vector_room) {
                uint32_t room = vector_room ? vector_room * 2 : 64;
                Vector *grown = realloc(vectors, room * sizeof *grown);
                if (!grown) stop(NO_MEMORY);
                vectors = grown;
                vector_room = room;
            }
            position = ++vector_slots;
            vectors[position - 1].generation = 1;
        }
        v = &vectors[position - 1];
        v->values = malloc(PAGE);
        if (!v->values) stop(NO_MEMORY);
        v->len = v->parent = 0;
        v->bytes = PAGE;
        v->nested = nested;
        vector_bytes += PAGE;
        key = (int64_t)((uint64_t)v->generation << 32 | position);
    } else {
        v = vector_at(key);
    }
    if (v->len == vector_capacity(v->bytes)) {
        if (v->bytes * 2 > MAX_VECTOR || vector_bytes + v->bytes > MAX_HEAP) stop(TOO_MUCH);
        int64_t *grown = realloc(v->values, (size_t)v->bytes * 2);
        if (!grown) stop(NO_MEMORY);
        v->values = grown;
        vector_bytes += v->bytes;
        v->bytes *= 2;
    }
    v->values[v->len++] = value;
    return key;
}

static void vector_release(int64_t key) {
    if (key == 0) return;
    Vector *v = vector_at(key);
    free(v->values);
    v->values = NULL;
    vector_bytes -= v->bytes;
    /* A slot that ran out of generations is never used again. */
    if (v->generation != UINT32_MAX) {
        v->generation++;
        v->next_free = vector_free;
        vector_free = (uint32_t)key;
    }
}

static void vector_root(int64_t key, int nested) {
    if (key == 0) return;
    Vector *v = vector_at(key);
    if (v->parent != 0 || v->nested != nested) stop("invalid vector ownership or nesting");
}

static int64_t *vector_item(int64_t key, int64_t index) {
    if (key == 0) stop(OUT_OF_BOUNDS);
    Vector *v = vector_at(key);
    if (index < 0 || index >= v->len) stop(OUT_OF_BOUNDS);
    return &v->values[index];
}

static int64_t vector_swap_remove(int64_t key, int64_t index) {
    int64_t *item = vector_item(key, index), value = *item;
    Vector *v = vector_at(key);
    *item = v->values[--v->len];
    return value;
}

static Vector *vector_child(int64_t parent, int64_t key) {
    if (key == 0) return NULL;
    Vector *v = vector_at(key);
    if (v->parent != parent || v->nested) stop("invalid nested vector ownership");
    return v;
}

static void vector_attach(int64_t parent, int64_t key) {
    if (key != 0) vector_at(key)->parent = parent;
}

static int64_t vector_detach(int64_t parent, int64_t key) {
    vector_child(parent, key);
    vector_attach(0, key);
    return key;
}

static int64_t vector_nested(int64_t op, int64_t outer, int64_t a, int64_t b) {
    switch (op) {
    case NESTED_PUSH:
        vector_root(a, 0);
        outer = vector_push(outer, a, 1);
        vector_attach(outer, a);
        return outer;
    case CHILD_GET:
    case CHILD_LEN: {
        int64_t key = *vector_item(outer, a);
        Vector *child = vector_child(outer, key);
        if (op == CHILD_LEN) return child ? child->len : 0;
        return *vector_item(key, b);
    }
    case NESTED_SET: {
        int64_t *item = vector_item(outer, a), previous = *item;
        vector_root(b, 0);
        vector_detach(outer, previous);
        *item = b;
        vector_attach(outer, b);
        vector_release(previous);
        return 0;
    }
    case NESTED_POP:
    case NESTED_TAKE: {
        Vector *v = outer ? vector_at(outer) : NULL;
        if (!v || v->len == 0) {
            if (op == NESTED_TAKE) stop("cannot unwrap pop from an empty vector");
            return 0;
        }
        int64_t child = vector_detach(outer, v->values[--v->len]);
        if (op == NESTED_TAKE) return child;
        vector_release(child);
        return 0;
    }
    case NESTED_SWAP: return vector_detach(outer, vector_swap_remove(outer, a));
    default: { /* clear, truncate and drop */
        int64_t keep = op == NESTED_TRUNCATE ? a : 0;
        if (keep < 0) stop("vector length must be nonnegative");
        if (outer == 0) return 0;
        Vector *v = vector_at(outer);
        while (v->len > keep) vector_release(vector_detach(outer, v->values[--v->len]));
        if (op == NESTED_DROP) vector_release(outer);
        return 0;
    }
    }
}

int64_t mikasa_rt_vector(int64_t op, int64_t key, int64_t a, int64_t b) {
    if (op >= NESTED_PUSH) {
        vector_root(key, 1);
        return vector_nested(op, key, a, b);
    }
    if (op == LEN || op == IS_EMPTY) {
        int64_t len = key ? vector_at(key)->len : 0;
        return op == LEN ? len : len == 0;
    }
    vector_root(key, 0);
    switch (op) {
    case PUSH: return vector_push(key, a, 0);
    case GET: return *vector_item(key, a);
    case SET: *vector_item(key, a) = b; return 0;
    case DROP: vector_release(key); return 0;
    case CLEAR:
        if (key) vector_at(key)->len = 0;
        return 0;
    case TRUNCATE:
        if (a < 0) stop("vector length must be nonnegative");
        if (key && a < vector_at(key)->len) vector_at(key)->len = a;
        return 0;
    case SWAP_REMOVE: return vector_swap_remove(key, a);
    case POP:
    case POP_UNWRAP: {
        Vector *v = key ? vector_at(key) : NULL;
        if (v && v->len > 0) {
            int64_t last = v->values[--v->len];
            return op == POP ? 0 : last;
        }
        if (op == POP_UNWRAP) stop("cannot unwrap pop from an empty vector");
        return 0;
    }
    default: stop("invalid vector operation");
    }
}

/* Only library code that already checked the bytes calls this. */
const char *mikasa_rt_text_from_bytes(int64_t key) {
    Vector *v = key ? vector_at(key) : NULL;
    if (!v || v->len == 0) return no_text.bytes;
    char *text = text_new(v->len);
    for (int64_t i = 0; i < v->len; i++) {
        if (v->values[i] < 0 || v->values[i] > 255) stop("invalid internal UTF-8 byte vector");
        text[i] = (char)v->values[i];
    }
    return text;
}

/* ---- files: the status codes of std/fs_native.mika */

enum {
    FS_OK, FS_MISSING, FS_DENIED, FS_IO, FS_BAD_PATH, FS_BAD_LIMIT, FS_NOT_FILE, FS_TOO_BIG,
    FS_NOT_UTF8, FS_NOT_DIRECTORY, FS_BAD_ENTRIES, FS_TOO_MANY, FS_NAMES_TOO_BIG,
    FS_NAME_NOT_UTF8, FS_TEMPORARY
};

#define FS_LARGEST (16 * MIB)
#define NAMES_LARGEST MIB

static int64_t fs_status;
/* The last listing: records like any other text, in order. */
static struct { int64_t count; const char *names[4096]; } listing;
static char *listing_bytes;

int64_t mikasa_rt_fs_status(void) { return fs_status; }

static int64_t fs_error(int error) {
    switch (error) {
    case ENOENT: return FS_MISSING;
    case EACCES:
    case EPERM: return FS_DENIED;
    case ENOTDIR: return FS_NOT_DIRECTORY;
    default: return FS_IO;
    }
}

static int fs_path_ok(const char *path) {
    int64_t size = text_size(path);
    return size > 0 && size <= 32768 && strlen(path) == (size_t)size;
}

static const char *fs_read_failed(int64_t status) {
    fs_status = status;
    return no_text.bytes;
}

const char *mikasa_rt_fs_read(const char *path, int64_t max) {
    struct stat info;
    if (max < 0 || max > FS_LARGEST) return fs_read_failed(FS_BAD_LIMIT);
    if (!fs_path_ok(path)) return fs_read_failed(FS_BAD_PATH);
    if (lstat(path, &info) != 0) {
        int64_t status = fs_error(errno);
        return fs_read_failed(status == FS_NOT_DIRECTORY ? FS_IO : status);
    }
    if (!S_ISREG(info.st_mode)) return fs_read_failed(FS_NOT_FILE);
    if (info.st_size > max) return fs_read_failed(FS_TOO_BIG);
    int fd = open(path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0) return fs_read_failed(fs_error(errno));
    int64_t before = mikasa_text_state[0], status = FS_OK, size = 0;
    char *text = text_record(info.st_size);
    if (!text) status = FS_TOO_BIG;
    while (status == FS_OK && size < info.st_size) {
        ssize_t n = read(fd, text + size, (size_t)(info.st_size - size));
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) status = FS_IO; /* an error, or the file shrank */
        else size += n;
    }
    close(fd);
    if (status == FS_OK && !utf8_valid(text, size)) status = FS_NOT_UTF8;
    if (status != FS_OK) {
        mikasa_text_state[0] = before;
        return fs_read_failed(status);
    }
    fs_status = FS_OK;
    return text;
}

int64_t mikasa_rt_fs_write(const char *path, const char *text) {
    int64_t size = text_size(text), done = 0;
    if (size > FS_LARGEST) return fs_status = FS_TOO_BIG, 0;
    if (!fs_path_ok(path)) return fs_status = FS_BAD_PATH, 0;
    size_t length = strlen(path);
    char *temporary = malloc(length + sizeof ".mikasa-tmp");
    if (!temporary) return fs_status = FS_IO, 0;
    memcpy(temporary, path, length);
    memcpy(temporary + length, ".mikasa-tmp", sizeof ".mikasa-tmp");
    int fd = open(temporary, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    if (fd < 0) {
        fs_status = errno == EEXIST ? FS_TEMPORARY : errno == ENOTDIR ? FS_IO : fs_error(errno);
        free(temporary);
        return 0;
    }
    int ok = 1;
    while (ok && done < size) {
        ssize_t n = write(fd, text + done, (size_t)(size - done));
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) ok = 0;
        else done += n;
    }
    ok = ok && fsync(fd) == 0;
    ok = close(fd) == 0 && ok;
    ok = ok && rename(temporary, path) == 0;
    if (!ok) unlink(temporary);
    free(temporary);
    fs_status = ok ? FS_OK : FS_IO;
    return 0;
}

static int name_order(const void *a, const void *b) {
    const char *x = *(const char *const *)a, *y = *(const char *const *)b;
    int64_t left = text_size(x), right = text_size(y);
    int order = memcmp(x, y, (size_t)(left < right ? left : right));
    return order ? order : (left > right) - (left < right);
}

int64_t mikasa_rt_fs_list(const char *path, int64_t max) {
    listing.count = 0;
    if (max < 0 || max > 4096) return fs_status = FS_BAD_ENTRIES, 0;
    if (!fs_path_ok(path)) return fs_status = FS_BAD_PATH, 0;
    /* Room for every name with its length, its zero and its padding. */
    if (!listing_bytes) listing_bytes = malloc(NAMES_LARGEST + 4096 * 24);
    if (!listing_bytes) return fs_status = FS_IO, 0;
    DIR *directory = opendir(path);
    if (!directory) return fs_status = fs_error(errno), 0;
    int64_t status = FS_OK, bytes = 0, at = 0;
    struct dirent *entry;
    while (status == FS_OK && (errno = 0, entry = readdir(directory))) {
        const char *name = entry->d_name;
        if (strcmp(name, ".") == 0 || strcmp(name, "..") == 0) continue;
        int64_t size = (int64_t)strlen(name);
        bytes += size;
        if (listing.count >= max) status = FS_TOO_MANY;
        else if (bytes > NAMES_LARGEST) status = FS_NAMES_TOO_BIG;
        else if (!utf8_valid(name, size)) status = FS_NAME_NOT_UTF8;
        else {
            memcpy(listing_bytes + at, &size, 8);
            memcpy(listing_bytes + at + 8, name, (size_t)size + 1);
            listing.names[listing.count++] = listing_bytes + at + 8;
            at += (8 + size + 1 + 7) & ~(int64_t)7;
        }
    }
    if (status == FS_OK && errno != 0) status = FS_IO;
    closedir(directory);
    fs_status = status;
    if (status != FS_OK) return listing.count = 0;
    qsort(listing.names, (size_t)listing.count, sizeof listing.names[0], name_order);
    return (int64_t)&listing;
}

int64_t mikasa_rt_fs_names_len(int64_t names) { return names ? listing.count : 0; }

const char *mikasa_rt_fs_names_get(int64_t names, int64_t index) {
    return names && index >= 0 && index < listing.count ? listing.names[index] : no_text.bytes;
}

static int64_t fs_put(int fd, const char *bytes, int64_t size) {
    while (size > 0) {
        ssize_t n = write(fd, bytes, (size_t)size);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return -1;
        bytes += n;
        size -= n;
    }
    return 0;
}

/* The closed operations of the classic fs API; -1 reports a failure. */
int64_t mikasa_rt_fs_op(int64_t op, const char *path, const char *other) {
    struct stat info;
    if (!fs_path_ok(path)) return -1;
    switch (op) {
    case 0: case 1: case 2: case 3:
        if ((op < 2 ? stat(path, &info) : lstat(path, &info)) != 0) return -1;
        if (op & 1) return (int64_t)info.st_size;
        return S_ISREG(info.st_mode) ? 1 : S_ISDIR(info.st_mode) ? 2 : 3;
    case 4: case 5: {
        int fd = open(path, O_WRONLY | O_CREAT | O_CLOEXEC | (op == 4 ? O_TRUNC : O_APPEND), 0666);
        if (fd < 0) return -1;
        int64_t done = fs_put(fd, other, text_size(other));
        return close(fd) == 0 ? done : -1;
    }
    case 6: return mkdir(path, 0777) == 0 ? 0 : -1;
    case 7: return unlink(path) == 0 ? 0 : -1;
    case 8: return rmdir(path) == 0 ? 0 : -1;
    case 9: return fs_path_ok(other) && rename(path, other) == 0 ? 0 : -1;
    case 10: {
        if (!fs_path_ok(other)) return -1;
        int from = open(path, O_RDONLY | O_CLOEXEC);
        if (from < 0) return -1;
        if (fstat(from, &info) != 0 || !S_ISREG(info.st_mode)) return close(from), -1;
        int to = open(other, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, info.st_mode & 0777);
        if (to < 0) return close(from), -1;
        char chunk[16384];
        int64_t done = 0;
        for (;;) {
            ssize_t n = read(from, chunk, sizeof chunk);
            if (n < 0 && errno == EINTR) continue;
            if (n == 0) break;
            if (n < 0 || fs_put(to, chunk, n) != 0) { done = -1; break; }
        }
        close(from);
        return close(to) == 0 ? done : -1;
    }
    default: return -1;
    }
}

/* ---- clocks */

static const char CLOCK[] =
    "native time clock failure, negative duration or timestamp, or overflow";

int64_t mikasa_rt_time(int64_t value, int64_t op) {
    static const int64_t scales[] = {1, 1000, 1000000000, 1000, 1000000000};
    if (op <= 4) {
        struct timespec now;
        int64_t scale = scales[op], out;
        if (clock_gettime(op >= 3 ? CLOCK_MONOTONIC : CLOCK_REALTIME, &now) != 0 ||
            now.tv_sec < 0 || __builtin_mul_overflow((int64_t)now.tv_sec, scale, &out) ||
            __builtin_add_overflow(out, now.tv_nsec / (1000000000 / scale), &out))
            stop(CLOCK);
        return out;
    }
    if (value < 0) stop(CLOCK);
    if (op == 8) return value;
    int64_t nanos;
    if (__builtin_mul_overflow(value, op == 5 ? 1000000000 : op == 6 ? 1000000 : 1, &nanos))
        stop(CLOCK);
    struct timespec left = {nanos / 1000000000, nanos % 1000000000};
    while (nanosleep(&left, &left) != 0)
        if (errno != EINTR) stop(CLOCK);
    return 0;
}

/* ---- entry */

int mikasa_run(void) {
    char here;
    uint64_t top = (uint64_t)&here, bottom = 0;
#if defined(__APPLE__)
    pthread_t self = pthread_self();
    bottom = (uint64_t)pthread_get_stackaddr_np(self) - pthread_get_stacksize_np(self);
#else
    pthread_attr_t attributes;
    void *base;
    size_t size;
    if (pthread_getattr_np(pthread_self(), &attributes) == 0) {
        if (pthread_attr_getstack(&attributes, &base, &size) == 0) bottom = (uint64_t)base;
        pthread_attr_destroy(&attributes);
    }
#endif
    /* 512 KiB for Mikasa, as on the other targets, and room below it for the C that it
     * calls. A thread with a smaller stack gets what it has. */
    uint64_t budget = top - 512 * KIB, reserve = bottom + 128 * KIB;
    mikasa_stack_limit = budget > reserve ? budget : reserve;
    mikasa_text_state[0] = mikasa_text_state[1] = 0;
    return (int)mikasa_main();
}

/* A program built with this macro is a plain command-line executable. */
#ifdef MIKASA_AOT_MAIN
int main(void) { return mikasa_run(); }
#endif
