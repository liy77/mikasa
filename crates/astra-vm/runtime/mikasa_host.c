/*
 * Host operations of classic `@std` for native programs.
 *
 * scripts/gen-native-host.py compiles this file without a C library into the
 * position-independent blocks of the x86-64 images. The arm64 support library
 * appends it with HOST_LIBC defined. All state lives in one heap block, so the
 * compiled code has no writable globals.
 *
 * host_op(code, a, b, text) answers an integer. An operation that produces text
 * leaves it in `out` and answers its length. Negative answers: -1 absent or
 * failed, -2 beyond a native limit, -3 not UTF-8, -4 overflow.
 *    0  number of arguments after the program name
 *    1  argument a
 *    2  environment variable text
 *    3  one line of stdin, with its newline
 *    4  end the process with status a
 *    5  integer in [a, b)
 *    6  executable named by text, as `which` finds it
 *    7  contents of the file text, following links
 *    8  forget the pending process arguments
 *    9  append text to the pending process arguments
 *   10  stdout of the shell command text
 *   11  start the pending command in directory text
 *   12  write text and a newline to process a
 *   13  next stdout line of process a
 *   14  next stderr line of process a
 *   15  whether process a still runs
 *   16  stop process a and answer its status
 *   17  report text on stderr and stop with status 1
 */
typedef long long h_i64;
typedef unsigned long long h_u64;
typedef unsigned int h_u32;
typedef unsigned char h_u8;

#define H_NONE (-1)
#define H_LONG (-2)
#define H_INVALID (-3)
#define H_OVERFLOW (-4)
#define H_LIMIT (16LL * 1024 * 1024)
#define H_ARGS 4096
#define H_PROCS 64
#define H_AGAIN (-5)

typedef struct { char *at; h_i64 len, cap; } HBuf;
typedef struct { h_i64 fd; HBuf buf; h_i64 start; int ended; } HReader;
typedef struct {
    h_i64 id, pid, input, status;
    int ended;
    HReader out, err;
} HProc;

typedef struct HState {
    void *os[48];
    h_i64 *stack;
    h_i64 arg_count;
    char **arg_list;
    HBuf out, raw, name, path, other, search, exts, cmd;
    HBuf argv_text;
    h_i64 argv_at[H_ARGS];
    char *argv[H_ARGS + 1];
    h_i64 argc;
    int argv_bad;
    h_u64 seed;
    h_i64 next_id;
    HProc procs[H_PROCS];
    HBuf args_text;
    char **args_table;
    char in[16384];
    h_i64 in_at, in_len;
    int in_mode;
    unsigned short carry;
    unsigned short console[2048];
} HState;

/* ---- what each platform provides */
static void *os_alloc(HState *s, h_i64 size); /* zeroed */
static void os_free(HState *s, void *at, h_i64 size);
static void os_exit(HState *s, h_i64 status);
static void os_report(HState *s, const char *text, h_i64 len);
static h_u64 os_entropy(HState *s);
static h_i64 os_env(HState *s, const char *name, HBuf *out);
static int os_runnable(HState *s, const char *path);
static h_i64 os_open(HState *s, const char *path);
static h_i64 os_read(HState *s, h_i64 fd, char *to, h_i64 len);
static h_i64 os_stdin(HState *s, char *to, h_i64 len);
static h_i64 os_peek(HState *s, h_i64 fd, char *to, h_i64 len);
static int os_write(HState *s, h_i64 fd, const char *from, h_i64 len);
static void os_close(HState *s, h_i64 fd);
static int os_spawn(HState *s, const char *cwd, HProc *p, int capture);
static int os_wait(HState *s, HProc *p, int block);
static void os_kill(HState *s, HProc *p);
static void os_release(HState *s, HProc *p);
static int os_prepare(HState *s);

/* ---- bytes */

static void h_copy(char *to, const char *from, h_i64 n) {
    for (h_i64 i = 0; i < n; i++) to[i] = from[i];
}

static h_i64 h_len(const char *t) {
    h_i64 n = 0;
    while (t[n]) n++;
    return n;
}

static int h_same(const char *a, const char *b, h_i64 n) {
    for (h_i64 i = 0; i < n; i++)
        if (a[i] != b[i]) return 0;
    return 1;
}

static void h_drop(HState *s, HBuf *b) {
    if (b->at) os_free(s, b->at, b->cap);
    b->at = 0;
    b->len = b->cap = 0;
}

/* Room for `more` bytes and a terminating zero. */
static int h_room(HState *s, HBuf *b, h_i64 more) {
    h_i64 need = b->len + more + 8;
    if (need <= b->cap) return 1;
    if (need > 4 * H_LIMIT + 4096) return 0;
    h_i64 cap = b->cap ? b->cap * 2 : 256;
    while (cap < need) cap *= 2;
    char *at = os_alloc(s, cap);
    if (!at) return 0;
    if (b->at) {
        h_copy(at, b->at, b->len);
        os_free(s, b->at, b->cap);
    }
    b->at = at;
    b->cap = cap;
    return 1;
}

static int h_put(HState *s, HBuf *b, const char *from, h_i64 n) {
    if (!h_room(s, b, n)) return 0;
    h_copy(b->at + b->len, from, n);
    b->len += n;
    b->at[b->len] = 0;
    return 1;
}

static int h_puts(HState *s, HBuf *b, const char *from) { return h_put(s, b, from, h_len(from)); }

static int h_set(HState *s, HBuf *b, const char *from, h_i64 n) {
    b->len = 0;
    return h_put(s, b, from, n);
}

/* Length of the UTF-8 sequence at `t`, or minus the length of its invalid prefix. */
static h_i64 h_step(const char *t, h_i64 left) {
    const h_u8 *u = (const h_u8 *)t;
    int a = u[0], size, low = 0x80, high = 0xbf;
    if (a < 0x80) return 1;
    if (a >= 0xc2 && a < 0xe0) size = 2;
    else if (a >= 0xe0 && a < 0xf0) size = 3;
    else if (a >= 0xf0 && a < 0xf5) size = 4;
    else return -1;
    if (a == 0xe0) low = 0xa0;
    if (a == 0xed) high = 0x9f;
    if (a == 0xf0) low = 0x90;
    if (a == 0xf4) high = 0x8f;
    for (int i = 1; i < size; i++) {
        if (i >= left || u[i] < low || u[i] > high) return -i;
        low = 0x80;
        high = 0xbf;
    }
    return size;
}

static int h_valid(const char *t, h_i64 n) {
    for (h_i64 i = 0; i < n;) {
        h_i64 k = h_step(t + i, n - i);
        if (k < 0) return 0;
        i += k;
    }
    return 1;
}

static h_i64 h_answer(HState *s, const char *t, h_i64 n) {
    if (n > H_LIMIT) return H_LONG;
    if (!h_valid(t, n)) return H_INVALID;
    return h_set(s, &s->out, t, n) ? n : H_LONG;
}

static h_i64 h_lossy(HState *s, const char *t, h_i64 n) {
    if (!h_set(s, &s->out, "", 0)) return H_LONG;
    for (h_i64 i = 0; i < n;) {
        h_i64 k = h_step(t + i, n - i);
        if (s->out.len + 4 > H_LIMIT && s->out.len + (k < 0 ? 3 : k) > H_LIMIT) return H_LONG;
        if (k < 0) {
            if (!h_put(s, &s->out, "\xef\xbf\xbd", 3)) return H_LONG;
            i -= k;
        } else {
            if (!h_put(s, &s->out, t + i, k)) return H_LONG;
            i += k;
        }
    }
    return s->out.len;
}

/* `t` as a C string in `b`; text with a zero byte names nothing. */
static int h_cstr(HState *s, HBuf *b, const char *t, h_i64 n) {
    for (h_i64 i = 0; i < n; i++)
        if (!t[i]) return 0;
    return h_set(s, b, t, n);
}

static h_i64 h_drain(HState *s, h_i64 fd, HBuf *b) {
    b->len = 0;
    for (;;) {
        if (!h_room(s, b, 65536)) return H_LONG;
        h_i64 n = os_read(s, fd, b->at + b->len, 65536);
        if (n < 0) return H_NONE;
        if (n == 0) return b->len;
        b->len += n;
        if (b->len > H_LIMIT) return H_LONG;
    }
}

/* ---- paths */

#ifdef HOST_WINDOWS
#define H_SEP '\\'
static int h_sep(char c) { return c == '/' || c == '\\'; }
#else
#define H_SEP '/'
static int h_sep(char c) { return c == '/'; }
#endif

static int h_join(HState *s, HBuf *b, const char *dir, h_i64 n, const char *name) {
    if (!h_set(s, b, dir, n)) return 0;
#ifdef HOST_WINDOWS
    int bare = n == 2 && dir[1] == ':';
#else
    int bare = 0;
#endif
    if (n > 0 && !bare && !h_sep(dir[n - 1])) {
        char sep = H_SEP;
        if (!h_put(s, b, &sep, 1)) return 0;
    }
    return h_puts(s, b, name);
}

/* The next entry of a PATH value; -1 after the last. */
static h_i64 h_entry(HState *s, HBuf *list, h_i64 at, HBuf *dir) {
    if (at > list->len) return -1;
    h_set(s, dir, "", 0);
#ifdef HOST_WINDOWS
    int quoted = 0;
    for (; at < list->len; at++) {
        char c = list->at[at];
        if (c == '"') quoted = !quoted;
        else if (c == ';' && !quoted) break;
        else h_put(s, dir, &c, 1);
    }
#else
    for (; at < list->len && list->at[at] != ':'; at++) h_put(s, dir, list->at + at, 1);
#endif
    return at + 1;
}

#ifdef HOST_WINDOWS
static int h_alnum(char c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z');
}
static int h_blank(char c) { return c == ' ' || (c >= 9 && c <= 13); }

/* Where the last component of a Windows path starts. */
static h_i64 h_leaf(const char *t, h_i64 n) {
    h_i64 i = n;
    while (i > 0 && !h_sep(t[i - 1]) && !(i == 2 && t[1] == ':')) i--;
    return i;
}

/* Offset of the dot of an extension, or -1. */
static h_i64 h_ext(const char *t, h_i64 n) {
    h_i64 leaf = h_leaf(t, n);
    for (h_i64 i = n - 1; i > leaf; i--)
        if (t[i] == '.') return i;
    return -1;
}

static int h_candidate(HState *s, HBuf *path) {
    h_i64 n = path->len;
    if (n == 0 || h_sep(path->at[n - 1])) return 0;
    h_i64 leaf = h_leaf(path->at, n);
    const char *f = path->at + leaf;
    h_i64 m = n - leaf;
    if (m == 0 || (f[0] == '.' && (m == 1 || (m == 2 && f[1] == '.')))) return 0;
    if (h_ext(path->at, n) >= 0) return os_runnable(s, path->at);
    HBuf *e = &s->exts;
    for (h_i64 at = 0; at < e->len;) {
        h_i64 end = at;
        while (end < e->len && e->at[end] != ';') end++;
        h_i64 a = at, z = end;
        at = end + 1;
        while (a < z && h_blank(e->at[a])) a++;
        while (z > a && h_blank(e->at[z - 1])) z--;
        if (z - a < 2 || e->at[a] != '.') continue;
        int ok = 1;
        for (h_i64 i = a + 1; i < z; i++) ok &= h_alnum(e->at[i]);
        if (!ok) continue;
        path->len = n;
        if (!h_put(s, path, e->at + a, z - a)) return 0;
        if (os_runnable(s, path->at)) return 1;
    }
    path->len = n;
    path->at[n] = 0;
    return 0;
}
#else
static int h_candidate(HState *s, HBuf *path) { return os_runnable(s, path->at); }
#endif

static h_i64 h_which(HState *s, const char *t, h_i64 n) {
    if (n == 0 || !h_cstr(s, &s->name, t, n)) return H_NONE;
    int plain = !((t[0] == '.' && (n == 1 || (n == 2 && t[1] == '.'))));
    for (h_i64 i = 0; i < n; i++)
        if (h_sep(t[i])) plain = 0;
#ifdef HOST_WINDOWS
    if (n >= 2 && t[1] == ':') plain = 0;
    if (os_env(s, "PATHEXT", &s->exts) < 0) h_set(s, &s->exts, ".COM;.EXE;.BAT;.CMD", 19);
#endif
    if (!plain) {
        if (!h_set(s, &s->path, t, n)) return H_LONG;
        return h_candidate(s, &s->path) ? h_lossy(s, s->path.at, s->path.len) : H_NONE;
    }
    if (os_env(s, "PATH", &s->search) < 0) return H_NONE;
    for (h_i64 at = 0; (at = h_entry(s, &s->search, at, &s->other)) >= 0;) {
        if (!h_join(s, &s->path, s->other.at, s->other.len, s->name.at)) return H_LONG;
        if (h_candidate(s, &s->path)) return h_lossy(s, s->path.at, s->path.len);
    }
    return H_NONE;
}

/* ---- processes */

static void h_reset(HState *s) {
    s->argc = 0;
    s->argv_text.len = 0;
    s->argv_bad = 0;
}

static int h_push(HState *s, const char *t, h_i64 n) {
    for (h_i64 i = 0; i < n; i++)
        if (!t[i]) s->argv_bad = 1;
    if (s->argv_bad || s->argc >= H_ARGS || s->argv_text.len + n > 2 * 1024 * 1024) {
        s->argv_bad = 1;
        return 0;
    }
    s->argv_at[s->argc] = s->argv_text.len;
    if (!h_put(s, &s->argv_text, t, n)) {
        s->argv_bad = 1;
        return 0;
    }
    s->argv_text.len++;
    s->argc++;
    return 1;
}

static int h_start(HState *s, const char *cwd, HProc *p, int capture) {
    if (s->argv_bad || s->argc == 0) return 0;
    for (h_i64 i = 0; i < s->argc; i++) s->argv[i] = s->argv_text.at + s->argv_at[i];
    s->argv[s->argc] = 0;
    if (!s->argv[0][0]) return 0;
    p->ended = 0;
    p->status = -1;
    p->input = -1;
    p->out.fd = p->err.fd = -1;
    p->out.start = p->err.start = 0;
    p->out.ended = p->err.ended = 0;
    return os_spawn(s, cwd, p, capture);
}

static void h_fill(HState *s, HReader *r) {
    if (r->start > 0) {
        h_copy(r->buf.at, r->buf.at + r->start, r->buf.len - r->start);
        r->buf.len -= r->start;
        r->start = 0;
    }
    while (!r->ended && r->buf.len <= H_LIMIT) {
        if (!h_room(s, &r->buf, 65536)) return;
        h_i64 n = os_peek(s, r->fd, r->buf.at + r->buf.len, 65536);
        if (n == H_AGAIN) return;
        if (n <= 0) r->ended = 1;
        else r->buf.len += n;
    }
}

/* Both pipes are emptied together, so a child blocked on one does not stall the other. */
static void h_pump(HState *s, HProc *p) {
    h_fill(s, &p->out);
    h_fill(s, &p->err);
}

static h_i64 h_line(HState *s, HProc *p, HReader *r) {
    h_pump(s, p);
    if (r->ended == 2) return H_NONE;
    const char *t = r->buf.at + r->start;
    h_i64 left = r->buf.len - r->start, n = 0;
    while (n < left && t[n] != '\n') n++;
    h_i64 used = n;
    if (n < left) {
        used = n + 1;
        if (n > 0 && t[n - 1] == '\r') n--;
    } else if (!r->ended) {
        return left > H_LIMIT ? H_LONG : H_NONE;
    } else if (left == 0) {
        return H_NONE;
    }
    h_i64 got = h_answer(s, t, n);
    if (got == H_INVALID) {
        r->ended = 2;
        return H_NONE;
    }
    r->start += used;
    return got;
}

static HProc *h_proc(HState *s, h_i64 id) {
    if (id <= 0) return 0;
    for (int i = 0; i < H_PROCS; i++)
        if (s->procs[i].id == id) return &s->procs[i];
    return 0;
}

static h_i64 h_run(HState *s, const char *t, h_i64 n) {
    h_reset(s);
#ifdef HOST_WINDOWS
    h_push(s, "cmd", 3);
    h_push(s, "/C", 2);
#else
    h_push(s, "sh", 2);
    h_push(s, "-c", 2);
#endif
    h_push(s, t, n);
    HProc p;
    p.out.buf.at = p.err.buf.at = 0;
    if (!h_start(s, "", &p, 1)) return H_NONE;
    h_i64 got = h_drain(s, p.out.fd, &s->raw);
    os_close(s, p.out.fd);
    if (got < 0 && !os_wait(s, &p, 0)) os_kill(s, &p);
    os_wait(s, &p, 1);
    os_release(s, &p);
    return got < 0 ? got : h_lossy(s, s->raw.at, s->raw.len);
}

static h_i64 h_spawn(HState *s, const char *t, h_i64 n) {
    if (!h_cstr(s, &s->name, t, n)) return H_NONE;
    for (int i = 0; i < H_PROCS; i++) {
        HProc *p = &s->procs[i];
        if (p->id) continue;
        if (!h_start(s, s->name.at, p, 0)) return H_NONE;
        p->id = ++s->next_id;
        return p->id;
    }
    return H_LONG;
}

static h_i64 h_kill(HState *s, HProc *p) {
    if (!p->ended && !os_wait(s, p, 0)) os_kill(s, p);
    if (!p->ended) os_wait(s, p, 1);
    os_close(s, p->input);
    os_close(s, p->out.fd);
    os_close(s, p->err.fd);
    os_release(s, p);
    h_drop(s, &p->out.buf);
    h_drop(s, &p->err.buf);
    p->id = 0;
    return p->status;
}

/* ---- input */

static h_i64 h_readln(HState *s) {
    s->raw.len = 0;
    for (;;) {
        if (s->in_at == s->in_len) {
            h_i64 n = os_stdin(s, s->in, sizeof s->in);
            s->in_at = s->in_len = 0;
            if (n < 0) return H_NONE;
            if (n == 0) break;
            s->in_len = n;
        }
        h_i64 from = s->in_at;
        int done = 0;
        while (s->in_at < s->in_len && !done) done = s->in[s->in_at++] == '\n';
        if (s->raw.len + (s->in_at - from) > H_LIMIT) return H_LONG;
        if (!h_put(s, &s->raw, s->in + from, s->in_at - from)) return H_LONG;
        if (done) break;
    }
    if (s->raw.len == 0) return H_NONE;
    return h_answer(s, s->raw.at, s->raw.len);
}

static h_i64 h_rand(HState *s, h_i64 low, h_i64 high) {
    h_i64 span;
    if (__builtin_sub_overflow(high, low, &span)) return H_OVERFLOW;
    if (span < 1) span = 1;
    if (!s->seed) s->seed = os_entropy(s) | 1;
    /* splitmix64 */
    h_u64 x = s->seed += 0x9e3779b97f4a7c15ULL;
    x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9ULL;
    x = (x ^ (x >> 27)) * 0x94d049bb133111ebULL;
    x ^= x >> 31;
    return low + (h_i64)(x % (h_u64)span);
}

static h_i64 host_op(HState *s, h_i64 code, h_i64 a, h_i64 b, const char *t, h_i64 n) {
    HProc *p;
    s->out.len = 0;
    switch (code) {
    case 0:
        if (!os_prepare(s)) return H_LONG;
        return s->arg_count > 0 ? s->arg_count - 1 : 0;
    case 1:
        if (!os_prepare(s) || a < 0 || a >= s->arg_count - 1) return H_NONE;
        return h_answer(s, s->arg_list[a + 1], h_len(s->arg_list[a + 1]));
    case 2: {
        if (n == 0 || !h_cstr(s, &s->name, t, n)) return H_NONE;
        h_i64 got = os_env(s, s->name.at, &s->raw);
        return got < 0 ? got : h_answer(s, s->raw.at, s->raw.len);
    }
    case 3: return h_readln(s);
    case 4: os_exit(s, a); return 0;
    case 5: return h_rand(s, a, b);
    case 6: return h_which(s, t, n);
    case 7: {
        if (n == 0 || !h_cstr(s, &s->name, t, n)) return H_NONE;
        h_i64 fd = os_open(s, s->name.at);
        if (fd < 0) return H_NONE;
        h_i64 got = h_drain(s, fd, &s->raw);
        os_close(s, fd);
        return got < 0 ? got : h_answer(s, s->raw.at, s->raw.len);
    }
    case 8: h_reset(s); return 0;
    case 9: return h_push(s, t, n) ? 0 : H_NONE;
    case 10: return h_run(s, t, n);
    case 11: return h_spawn(s, t, n);
    case 12:
        p = h_proc(s, a);
        if (!p) return 0;
        h_pump(s, p);
        return os_write(s, p->input, t, n) && os_write(s, p->input, "\n", 1);
    case 13:
    case 14:
        p = h_proc(s, a);
        return p ? h_line(s, p, code == 13 ? &p->out : &p->err) : H_NONE;
    case 15:
        p = h_proc(s, a);
        if (!p) return 0;
        h_pump(s, p);
        return !p->ended && !os_wait(s, p, 0);
    case 16:
        p = h_proc(s, a);
        return p ? h_kill(s, p) : -1;
    case 17:
        os_report(s, t, n);
        os_report(s, "\n", 1);
        os_exit(s, 1);
        return 0;
    }
    return H_NONE;
}

/* ================================================================ Unix */

#ifndef HOST_WINDOWS

#ifdef HOST_LIBC
extern char **environ;
static void *os_alloc(HState *s, h_i64 size) { (void)s; return calloc(1, (size_t)size); }
static void os_free(HState *s, void *at, h_i64 size) { (void)s; (void)size; free(at); }
static void os_exit(HState *s, h_i64 status) { (void)s; _exit((int)status); }
static char **os_environ(HState *s) { (void)s; return environ; }
static h_i64 u_read(h_i64 fd, char *to, h_i64 n) {
    ssize_t r = read((int)fd, to, (size_t)n);
    return r < 0 ? -errno : r;
}
static h_i64 u_write(h_i64 fd, const char *from, h_i64 n) {
    ssize_t r = write((int)fd, from, (size_t)n);
    return r < 0 ? -errno : r;
}
static h_i64 u_send(h_i64 fd, const char *from, h_i64 n) {
#ifdef MSG_NOSIGNAL
    ssize_t r = send((int)fd, from, (size_t)n, MSG_NOSIGNAL);
#else
    ssize_t r = send((int)fd, from, (size_t)n, 0);
#endif
    return r < 0 ? -errno : r;
}
static void u_close(h_i64 fd) { close((int)fd); }
static h_i64 u_open(const char *path, int mode) {
    int flags = mode == 0 ? O_RDONLY : mode == 1 ? O_WRONLY : O_RDWR;
    return open(path, flags | O_CLOEXEC);
}
static h_i64 u_mode(const char *path) {
    struct stat info;
    if (stat(path, &info) != 0) return -1;
    return S_ISREG(info.st_mode) ? (info.st_mode & 0111) != 0 : 0;
}
static int u_pipe(int fds[2], int pair) {
    if ((pair ? socketpair(AF_UNIX, SOCK_STREAM, 0, fds) : pipe(fds)) != 0) return 0;
    for (int i = 0; i < 2; i++) {
        fcntl(fds[i], F_SETFD, FD_CLOEXEC);
#ifdef SO_NOSIGPIPE
        int on = 1;
        if (pair) setsockopt(fds[i], SOL_SOCKET, SO_NOSIGPIPE, &on, sizeof on);
#endif
    }
    return 1;
}
static void u_nonblock(h_i64 fd) { fcntl((int)fd, F_SETFL, fcntl((int)fd, F_GETFL) | O_NONBLOCK); }
static h_i64 u_high(h_i64 fd) { return fcntl((int)fd, F_DUPFD_CLOEXEC, 3); }
static h_i64 u_fork(void) {
#if defined(__APPLE__) && TARGET_OS_IPHONE
    return -1;
#else
    return fork();
#endif
}
static void u_dup(h_i64 from, h_i64 to) { dup2((int)from, (int)to); }
static int u_chdir(const char *path) { return chdir(path) == 0; }
static h_i64 u_exec(const char *path, char **argv, char **env) {
    execve(path, argv, env);
    return -errno;
}
static h_i64 u_wait(h_i64 pid, int *status, int block) {
    pid_t r = waitpid((pid_t)pid, status, block ? 0 : WNOHANG);
    return r < 0 ? -errno : r;
}
static void u_kill(h_i64 pid) { kill((pid_t)pid, SIGKILL); }
static h_u64 os_entropy(HState *s) {
    struct timespec now;
    (void)s;
    clock_gettime(CLOCK_REALTIME, &now);
    return (h_u64)now.tv_sec * 1000000000ULL + (h_u64)now.tv_nsec + ((h_u64)getpid() << 40);
}
static int os_prepare(HState *s) {
    if (s->arg_list) return 1;
#ifdef __APPLE__
    s->arg_count = *_NSGetArgc();
    s->arg_list = *_NSGetArgv();
#else
    int fd = open("/proc/self/cmdline", O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 1;
    h_i64 got = h_drain(s, fd, &s->args_text);
    close(fd);
    if (got < 0) return 0;
    h_i64 count = 0;
    for (h_i64 i = 0; i < got; i++) count += s->args_text.at[i] == 0;
    s->args_table = os_alloc(s, (count + 1) * 8);
    if (!s->args_table) return 0;
    for (h_i64 i = 0, k = 0; k < count; k++) {
        s->args_table[k] = s->args_text.at + i;
        i += h_len(s->args_text.at + i) + 1;
    }
    s->arg_count = count;
    s->arg_list = s->args_table;
#endif
    return 1;
}
#define U_INTR EINTR
#define U_AGAIN EAGAIN
#define U_NOENT ENOENT
#define U_ACCES EACCES
#define U_NOTDIR ENOTDIR
#else
static h_i64 u_sys(h_i64 n, h_i64 a, h_i64 b, h_i64 c, h_i64 d, h_i64 e, h_i64 f) {
    register h_i64 r10 __asm__("r10") = d;
    register h_i64 r8 __asm__("r8") = e;
    register h_i64 r9 __asm__("r9") = f;
    h_i64 r;
    __asm__ volatile("syscall"
                     : "=a"(r)
                     : "a"(n), "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9)
                     : "rcx", "r11", "memory");
    return r;
}
#define U3(n, a, b, c) u_sys(n, (h_i64)(a), (h_i64)(b), (h_i64)(c), 0, 0, 0)
#define U4(n, a, b, c, d) u_sys(n, (h_i64)(a), (h_i64)(b), (h_i64)(c), (h_i64)(d), 0, 0)
#define U_INTR 4
#define U_AGAIN 11
#define U_NOENT 2
#define U_ACCES 13
#define U_NOTDIR 20
static void *os_alloc(HState *s, h_i64 size) {
    (void)s;
    h_i64 r = u_sys(9, 0, size, 3, 0x22, -1, 0);
    return r < 0 && r > -4096 ? 0 : (void *)r;
}
static void os_free(HState *s, void *at, h_i64 size) { (void)s; U3(11, at, size, 0); }
static void os_exit(HState *s, h_i64 status) { (void)s; U3(231, status, 0, 0); }
static char **os_environ(HState *s) { return (char **)(s->stack + 2 + s->stack[0]); }
static h_i64 u_read(h_i64 fd, char *to, h_i64 n) { return U3(0, fd, to, n); }
static h_i64 u_write(h_i64 fd, const char *from, h_i64 n) { return U3(1, fd, from, n); }
static h_i64 u_send(h_i64 fd, const char *from, h_i64 n) {
    return u_sys(44, fd, (h_i64)from, n, 0x4000, 0, 0);
}
static void u_close(h_i64 fd) { U3(3, fd, 0, 0); }
static h_i64 u_open(const char *path, int mode) { return U4(257, -100, path, mode | 0x80000, 0); }
static h_i64 u_mode(const char *path) {
    h_u32 info[36];
    if (U4(262, -100, path, info, 0) < 0) return -1;
    return (info[6] & 0xf000) == 0x8000 && (info[6] & 0111) != 0;
}
static int u_pipe(int fds[2], int pair) {
    return (pair ? U4(53, 1, 1 | 0x80000, 0, fds) : U3(293, fds, 0x80000, 0)) == 0;
}
static void u_nonblock(h_i64 fd) { U3(72, fd, 4, U3(72, fd, 3, 0) | 0x800); }
static h_i64 u_high(h_i64 fd) { return U3(72, fd, 1030, 3); }
static h_i64 u_fork(void) { return U3(57, 0, 0, 0); }
static void u_dup(h_i64 from, h_i64 to) { U3(33, from, to, 0); }
static int u_chdir(const char *path) { return U3(80, path, 0, 0) == 0; }
static h_i64 u_exec(const char *path, char **argv, char **env) { return U3(59, path, argv, env); }
static h_i64 u_wait(h_i64 pid, int *status, int block) { return U4(61, pid, status, block ? 0 : 1, 0); }
static void u_kill(h_i64 pid) { U3(62, pid, 9, 0); }
static h_u64 os_entropy(HState *s) {
    h_u64 x = 0;
    (void)s;
    if (U3(318, &x, 8, 0) != 8) {
        h_i64 now[2];
        U3(228, 0, now, 0);
        x = (h_u64)now[0] * 1000000000ULL + (h_u64)now[1];
    }
    return x;
}
static int os_prepare(HState *s) {
    s->arg_count = s->stack[0];
    s->arg_list = (char **)(s->stack + 1);
    return 1;
}
#endif

static const char *u_env(HState *s, const char *name) {
    h_i64 n = h_len(name);
    for (char **e = os_environ(s); e && *e; e++)
        if (h_same(*e, name, n) && (*e)[n] == '=') return *e + n + 1;
    return 0;
}

static h_i64 os_env(HState *s, const char *name, HBuf *out) {
    const char *v = u_env(s, name);
    if (!v) return H_NONE;
    return h_set(s, out, v, h_len(v)) ? out->len : H_LONG;
}

static int os_runnable(HState *s, const char *path) { (void)s; return u_mode(path) == 1; }
static h_i64 os_open(HState *s, const char *path) { (void)s; return u_open(path, 0); }
static void os_close(HState *s, h_i64 fd) { (void)s; if (fd >= 0) u_close(fd); }

static h_i64 os_read(HState *s, h_i64 fd, char *to, h_i64 len) {
    (void)s;
    h_i64 r;
    do r = u_read(fd, to, len); while (r == -U_INTR);
    return r < 0 ? H_NONE : r;
}

static h_i64 os_stdin(HState *s, char *to, h_i64 len) { return os_read(s, 0, to, len > 8192 ? 8192 : len); }

static h_i64 os_peek(HState *s, h_i64 fd, char *to, h_i64 len) {
    (void)s;
    h_i64 r;
    do r = u_read(fd, to, len); while (r == -U_INTR);
    if (r == -U_AGAIN) return H_AGAIN;
    return r < 0 ? H_NONE : r;
}

static int u_all(h_i64 fd, const char *from, h_i64 len, int sock) {
    while (len > 0) {
        h_i64 r = sock ? u_send(fd, from, len) : u_write(fd, from, len);
        if (r == -U_INTR) continue;
        if (r <= 0) return 0;
        from += r;
        len -= r;
    }
    return 1;
}

static int os_write(HState *s, h_i64 fd, const char *from, h_i64 len) { (void)s; return u_all(fd, from, len, 1); }
static void os_report(HState *s, const char *text, h_i64 len) { (void)s; u_all(2, text, len, 0); }

/* Keep descriptors clear of the three the child replaces. */
static int u_lift(int *fd) {
    if (*fd > 2) return 1;
    h_i64 r = u_high(*fd);
    u_close(*fd);
    *fd = (int)r;
    return r >= 0;
}

static void u_shut(int *fds, int n) {
    for (int i = 0; i < n; i++)
        if (fds[i] >= 0) u_close(fds[i]);
}

/* fds: child in, parent in, parent out, child out, parent err, child err, report, report end */
static int os_spawn(HState *s, const char *cwd, HProc *p, int capture) {
    int fds[8];
    for (int i = 0; i < 8; i++) fds[i] = -1;
    const char *program = s->argv[0];
    int plain = 1;
    for (const char *c = program; *c; c++)
        if (*c == '/') plain = 0;
    const char *search = u_env(s, "PATH");
    if (!search) search = "/bin:/usr/bin";
    if (!h_set(s, &s->search, search, h_len(search)) || !h_room(s, &s->path, s->search.len + h_len(program) + 8))
        return 0;
    int ok;
    if (capture) {
        fds[0] = (int)u_open("/dev/null", 2);
        fds[5] = fds[0] < 0 ? -1 : (int)u_high(fds[0]);
        ok = fds[0] >= 0 && fds[5] >= 0 && u_pipe(fds + 2, 0);
    } else {
        ok = u_pipe(fds, 1) && u_pipe(fds + 2, 0) && u_pipe(fds + 4, 0);
    }
    ok = ok && u_pipe(fds + 6, 0);
    for (int i = 0; ok && i < 8; i++)
        if (fds[i] >= 0) ok = u_lift(&fds[i]);
    h_i64 pid = ok ? u_fork() : -1;
    if (pid < 0) {
        u_shut(fds, 8);
        return 0;
    }
    if (pid == 0) {
        u_dup(fds[0], 0);
        u_dup(fds[3], 1);
        u_dup(fds[5], 2);
        char **env = os_environ(s);
        h_i64 r = -U_NOENT;
        if (*cwd && !u_chdir(cwd)) {
        } else if (!plain) {
            r = u_exec(program, s->argv, env);
        } else {
            char *at = s->search.at;
            for (;;) {
                h_i64 n = 0, k = 0;
                while (at[n] && at[n] != ':') n++;
                h_copy(s->path.at, at, n);
                k = n;
                if (n > 0 && at[n - 1] != '/') s->path.at[k++] = '/';
                h_copy(s->path.at + k, program, h_len(program) + 1);
                r = u_exec(s->path.at, s->argv, env);
                if (r != -U_NOENT && r != -U_ACCES && r != -U_NOTDIR) break;
                if (!at[n]) break;
                at += n + 1;
            }
        }
        u_all(fds[7], (const char *)&r, 8, 0);
        os_exit(s, 127);
    }
    u_close(fds[0]);
    u_close(fds[3]);
    u_close(fds[5]);
    u_close(fds[7]);
    h_i64 failed = 0;
    h_i64 told = os_read(s, fds[6], (char *)&failed, 8);
    u_close(fds[6]);
    p->pid = pid;
    if (told != 0) {
        os_close(s, fds[1]);
        u_close(fds[2]);
        os_close(s, fds[4]);
        os_wait(s, p, 1);
        return 0;
    }
    p->input = fds[1];
    p->out.fd = fds[2];
    p->err.fd = fds[4];
    if (!capture) {
        u_nonblock(fds[2]);
        u_nonblock(fds[4]);
    }
    return 1;
}

static int os_wait(HState *s, HProc *p, int block) {
    (void)s;
    if (p->ended) return 1;
    int status = 0;
    h_i64 r;
    do r = u_wait(p->pid, &status, block); while (r == -U_INTR);
    if (r == 0) return 0;
    p->ended = 1;
    p->status = r > 0 && (status & 0x7f) == 0 ? (status >> 8) & 0xff : -1;
    return 1;
}

static void os_kill(HState *s, HProc *p) { (void)s; u_kill(p->pid); }
static void os_release(HState *s, HProc *p) { (void)s; (void)p; }

#else
/* ================================================================ Windows */

#define W __attribute__((ms_abi))
typedef unsigned short h_w;
typedef void *h_p;

#define W_API(X) \
    X(0, void, ExitProcess, (h_u32)) \
    X(1, h_p, GetStdHandle, (h_u32)) \
    X(2, int, WriteFile, (h_p, const void *, h_u32, h_u32 *, h_p)) \
    X(3, h_p, VirtualAlloc, (h_p, h_u64, h_u32, h_u32)) \
    X(4, int, VirtualFree, (h_p, h_u64, h_u32)) \
    X(5, int, ReadFile, (h_p, void *, h_u32, h_u32 *, h_p)) \
    X(6, h_u32, GetLastError, (void)) \
    X(7, h_p, CreateFileW, (const h_w *, h_u32, h_u32, h_p, h_u32, h_u32, h_p)) \
    X(8, int, CloseHandle, (h_p)) \
    X(9, h_u32, GetFileAttributesW, (const h_w *)) \
    X(10, int, MultiByteToWideChar, (h_u32, h_u32, const char *, int, h_w *, int)) \
    X(11, int, WideCharToMultiByte, (h_u32, h_u32, const h_w *, int, char *, int, h_p, h_p)) \
    X(12, h_u32, WaitForSingleObject, (h_p, h_u32)) \
    X(13, void, SetLastError, (h_u32)) \
    X(14, h_u32, GetEnvironmentVariableW, (const h_w *, h_w *, h_u32)) \
    X(15, int, CreateProcessW, (const h_w *, h_w *, h_p, h_p, int, h_u32, h_p, const h_w *, h_p, h_p)) \
    X(16, int, GetExitCodeProcess, (h_p, h_u32 *)) \
    X(17, int, PeekNamedPipe, (h_p, h_p, h_u32, h_p, h_u32 *, h_p)) \
    X(18, h_w *, GetCommandLineW, (void)) \
    X(19, int, CreatePipe, (h_p *, h_p *, h_p, h_u32)) \
    X(20, int, SetHandleInformation, (h_p, h_u32, h_u32)) \
    X(21, int, TerminateProcess, (h_p, h_u32)) \
    X(22, int, GetConsoleMode, (h_p, h_u32 *)) \
    X(23, int, ReadConsoleW, (h_p, h_p, h_u32, h_u32 *, h_p)) \
    X(24, int, QueryPerformanceCounter, (h_i64 *)) \
    X(25, void, GetSystemTimeAsFileTime, (h_u64 *)) \
    X(26, h_u32, GetModuleFileNameW, (h_p, h_w *, h_u32)) \
    X(27, h_u32, GetSystemDirectoryW, (h_w *, h_u32)) \
    X(28, h_u32, GetWindowsDirectoryW, (h_w *, h_u32)) \
    X(29, h_p, GetProcessHeap, (void)) \
    X(30, h_p, HeapAlloc, (h_p, h_u32, h_u64)) \
    X(31, int, HeapFree, (h_p, h_u32, h_p)) \
    X(32, h_u32, GetCurrentProcessId, (void))

#define W_TYPE(i, r, name, args) typedef r(W *T_##name) args; enum { I_##name = i };
W_API(W_TYPE)
#define W_NAME(i, r, name, args) #name "\0"
#define API(name) ((T_##name)s->os[I_##name])
#define W_BAD ((h_p)(h_i64)-1)

static void *os_alloc(HState *s, h_i64 size) { return API(HeapAlloc)(s->os[40], 8, (h_u64)size); }
static void os_free(HState *s, void *at, h_i64 size) { (void)size; API(HeapFree)(s->os[40], 0, at); }
static void os_exit(HState *s, h_i64 status) { API(ExitProcess)((h_u32)status); }

static h_u64 os_entropy(HState *s) {
    h_i64 ticks = 0;
    h_u64 now = 0;
    API(QueryPerformanceCounter)(&ticks);
    API(GetSystemTimeAsFileTime)(&now);
    return now ^ ((h_u64)ticks * 0x9e3779b97f4a7c15ULL) ^ ((h_u64)API(GetCurrentProcessId)() << 32);
}

static h_i64 w_len(const h_w *t) {
    h_i64 n = 0;
    while (t[n]) n++;
    return n;
}

/* A zero-terminated UTF-16 copy, released with os_free. */
static h_w *w_wide(HState *s, const char *t) {
    int n = API(MultiByteToWideChar)(65001, 0, t, -1, 0, 0);
    if (n <= 0) return 0;
    h_w *w = os_alloc(s, (h_i64)n * 2);
    if (w) API(MultiByteToWideChar)(65001, 0, t, -1, w, n);
    return w;
}

static h_i64 w_narrow(HState *s, const h_w *w, h_i64 n, HBuf *out, int strict) {
    h_set(s, out, "", 0);
    if (n == 0) return 0;
    h_u32 flags = strict ? 0x80 : 0;
    int size = API(WideCharToMultiByte)(65001, flags, w, (int)n, 0, 0, 0, 0);
    if (size <= 0) return H_INVALID;
    if (!h_room(s, out, size)) return H_LONG;
    API(WideCharToMultiByte)(65001, flags, w, (int)n, out->at, size, 0, 0);
    out->len = size;
    out->at[size] = 0;
    return size;
}

static h_i64 w_env(HState *s, const char *name, HBuf *out, int strict) {
    h_w *key = w_wide(s, name);
    if (!key) return H_LONG;
    h_u32 cap = 256;
    h_i64 got;
    for (;;) {
        h_w *v = os_alloc(s, (h_i64)cap * 2 + 2);
        if (!v) { got = H_LONG; break; }
        API(SetLastError)(0);
        h_u32 n = API(GetEnvironmentVariableW)(key, v, cap);
        if (n >= cap) {
            os_free(s, v, 0);
            cap = n + 1;
            continue;
        }
        got = n == 0 && API(GetLastError)() == 203 ? H_NONE : w_narrow(s, v, n, out, strict);
        os_free(s, v, 0);
        break;
    }
    os_free(s, key, 0);
    return got;
}

static h_i64 os_env(HState *s, const char *name, HBuf *out) { return w_env(s, name, out, 0); }

static int os_runnable(HState *s, const char *path) {
    h_w *w = w_wide(s, path);
    if (!w) return 0;
    h_u32 a = API(GetFileAttributesW)(w);
    os_free(s, w, 0);
    return a != 0xffffffffu && !(a & 0x10);
}

static h_i64 os_open(HState *s, const char *path) {
    h_w *w = w_wide(s, path);
    if (!w) return -1;
    h_p f = API(CreateFileW)(w, 0x80000000u, 7, 0, 3, 0x80, 0);
    os_free(s, w, 0);
    return (h_i64)f;
}

static void os_close(HState *s, h_i64 fd) {
    if (fd != -1 && fd != 0) API(CloseHandle)((h_p)fd);
}

static h_i64 os_read(HState *s, h_i64 fd, char *to, h_i64 len) {
    h_u32 n = 0;
    if (API(ReadFile)((h_p)fd, to, (h_u32)len, &n, 0)) return n;
    h_u32 e = API(GetLastError)();
    return e == 109 || e == 38 ? 0 : H_NONE;
}

static h_i64 os_stdin(HState *s, char *to, h_i64 len) {
    h_p in = API(GetStdHandle)((h_u32)-10);
    if (!in || in == W_BAD) return 0;
    if (!s->in_mode) {
        h_u32 mode;
        s->in_mode = API(GetConsoleMode)(in, &mode) ? 2 : 1;
    }
    if (s->in_mode == 1) return os_read(s, (h_i64)in, to, len);
    for (;;) {
        h_u32 have = 0, n = 0;
        if (s->carry) s->console[have++] = s->carry;
        s->carry = 0;
        if (!API(ReadConsoleW)(in, s->console + have, 2040, &n, 0)) return H_NONE;
        if (n == 0) return 0;
        n += have;
        for (h_u32 i = 0; i < n; i++)
            if (s->console[i] == 0x1a) n = i;
        if (n == 0) return 0;
        if (s->console[n - 1] >= 0xd800 && s->console[n - 1] < 0xdc00) s->carry = s->console[--n];
        if (n == 0) continue;
        int size = API(WideCharToMultiByte)(65001, 0, s->console, (int)n, to, (int)len, 0, 0);
        return size > 0 ? size : H_NONE;
    }
}

static h_i64 os_peek(HState *s, h_i64 fd, char *to, h_i64 len) {
    h_u32 ready = 0;
    if (!API(PeekNamedPipe)((h_p)fd, 0, 0, 0, &ready, 0)) return 0;
    if (ready == 0) return H_AGAIN;
    return os_read(s, fd, to, ready < len ? ready : len);
}

static int os_write(HState *s, h_i64 fd, const char *from, h_i64 len) {
    while (len > 0) {
        h_u32 n = 0;
        if (!API(WriteFile)((h_p)fd, from, (h_u32)len, &n, 0) || n == 0) return 0;
        from += n;
        len -= n;
    }
    return 1;
}

static void os_report(HState *s, const char *text, h_i64 len) {
    os_write(s, (h_i64)API(GetStdHandle)((h_u32)-12), text, len);
}

static void w_unit(HState *s, HBuf *b, h_w u) { h_put(s, b, (const char *)&u, 2); }

/* The splitting rules of the Microsoft C runtime, as Rust applies them. */
static int os_prepare(HState *s) {
    if (s->arg_list) return 1;
    const h_w *c = API(GetCommandLineW)();
    HBuf w = {0, 0, 0};
    h_i64 count = 1;
    int quoted = 0;
    for (; *c; c++) {
        if (*c == '"') quoted = !quoted;
        else if (!quoted && (*c == ' ' || *c == '\t')) break;
        else w_unit(s, &w, *c);
    }
    w_unit(s, &w, 0);
    for (;;) {
        while (*c == ' ' || *c == '\t') c++;
        if (!*c) break;
        quoted = 0;
        while (*c) {
            if (*c == '\\') {
                int k = 0;
                while (*c == '\\') { k++; c++; }
                if (*c == '"') {
                    for (int i = 0; i < k / 2; i++) w_unit(s, &w, '\\');
                    if (k & 1) w_unit(s, &w, *c++);
                } else {
                    for (int i = 0; i < k; i++) w_unit(s, &w, '\\');
                }
            } else if (*c == '"') {
                if (quoted && c[1] == '"') { w_unit(s, &w, '"'); c += 2; }
                else { quoted = !quoted; c++; }
            } else if (!quoted && (*c == ' ' || *c == '\t')) {
                break;
            } else {
                w_unit(s, &w, *c++);
            }
        }
        w_unit(s, &w, 0);
        count++;
    }
    h_i64 got = w_narrow(s, (const h_w *)w.at, w.len / 2, &s->args_text, 0);
    h_drop(s, &w);
    if (got < 0) return 0;
    s->args_table = os_alloc(s, (count + 1) * 8);
    if (!s->args_table) return 0;
    for (h_i64 i = 0, k = 0; k < count; k++) {
        s->args_table[k] = s->args_text.at + i;
        i += h_len(s->args_text.at + i) + 1;
    }
    s->arg_count = count;
    s->arg_list = s->args_table;
    return 1;
}

static int w_is(const char *ext, const char *want) {
    for (; *ext && *want; ext++, want++) {
        char c = *ext >= 'A' && *ext <= 'Z' ? *ext + 32 : *ext;
        if (c != *want) return 0;
    }
    return !*ext && !*want;
}

static int w_try(HState *s, const char *dir, h_i64 n, const char *name, int exe) {
    if (!h_join(s, &s->path, dir, n, name)) return 0;
    if (exe && !h_puts(s, &s->path, ".exe")) return 0;
    return os_runnable(s, s->path.at);
}

static int w_system(HState *s, int which) {
    h_w *w = os_alloc(s, 65536 * 2);
    if (!w) return 0;
    h_u32 n = which == 0 ? API(GetModuleFileNameW)(0, w, 65536)
            : which == 1 ? API(GetSystemDirectoryW)(w, 65536)
            : API(GetWindowsDirectoryW)(w, 65536);
    h_i64 got = n && n < 65536 ? w_narrow(s, w, n, &s->other, 0) : -1;
    os_free(s, w, 0);
    if (got <= 0) return 0;
    if (which == 0) {
        s->other.len = h_leaf(s->other.at, s->other.len);
        s->other.at[s->other.len] = 0;
    }
    return 1;
}

/* Finds the program in the order Rust's Command uses. */
static int w_find(HState *s, const char *name) {
    h_i64 n = h_len(name), leaf = h_leaf(name, n);
    if (leaf == n) return 0;
    if (leaf > 0) {
        if (!h_set(s, &s->path, name, n)) return 0;
        if (n >= 4 && w_is(name + n - 4, ".exe")) return 1;
        h_puts(s, &s->path, ".exe");
        if (os_runnable(s, s->path.at)) return 1;
        return h_set(s, &s->path, name, n);
    }
    int exe = 1;
    for (h_i64 i = 0; i < n; i++)
        if (name[i] == '.') exe = 0;
    for (int i = 0; i < 3; i++)
        if (w_system(s, i) && w_try(s, s->other.at, s->other.len, name, exe)) return 1;
    if (os_env(s, "PATH", &s->search) < 0) return 0;
    for (h_i64 at = 0; (at = h_entry(s, &s->search, at, &s->other)) >= 0;)
        if (s->other.len > 0 && w_try(s, s->other.at, s->other.len, name, exe)) return 1;
    return 0;
}

static void w_slashes(HState *s, h_i64 k) {
    while (k-- > 0) h_put(s, &s->cmd, "\\", 1);
}

static void w_quote(HState *s, const char *a) {
    int quote = !*a;
    for (const char *c = a; *c; c++)
        if (*c == ' ' || *c == '\t') quote = 1;
    if (quote) h_put(s, &s->cmd, "\"", 1);
    h_i64 k = 0;
    for (const char *c = a; *c; c++) {
        if (*c == '\\') { k++; continue; }
        w_slashes(s, *c == '"' ? k * 2 + 1 : k);
        k = 0;
        h_put(s, &s->cmd, c, 1);
    }
    w_slashes(s, quote ? k * 2 : k);
    if (quote) h_put(s, &s->cmd, "\"", 1);
}

/* Batch files go through cmd.exe, whose parser needs every argument quoted. */
static int w_batch(HState *s, const char *a) {
    for (const char *c = a; *c; c++)
        if (*c == '\r' || *c == '\n') return 0;
    h_put(s, &s->cmd, "\"", 1);
    h_i64 k = 0;
    for (const char *c = a; *c; c++) {
        if (*c == '\\') { k++; continue; }
        w_slashes(s, *c == '"' ? k * 2 : k);
        k = 0;
        if (*c == '"') h_put(s, &s->cmd, "\"", 1);
        if (*c == '%') h_puts(s, &s->cmd, "%%cd:~,%");
        else h_put(s, &s->cmd, c, 1);
    }
    w_slashes(s, k * 2);
    h_put(s, &s->cmd, "\"", 1);
    return 1;
}

typedef struct { h_u32 size; h_p descriptor; int inherit; } WSec;
typedef struct {
    h_u32 size;
    h_p reserved, desktop, title;
    h_u32 x, y, w, h, cx, cy, fill, flags;
    unsigned short show, reserved2;
    h_p reserved3, in, out, err;
} WStart;
typedef struct { h_p process, thread; h_u32 pid, tid; } WInfo;

static int w_pipe(HState *s, WSec *sec, h_p *mine, h_p *theirs, int input) {
    h_p r, w;
    if (!API(CreatePipe)(&r, &w, sec, 65536)) return 0;
    *mine = input ? w : r;
    *theirs = input ? r : w;
    API(SetHandleInformation)(*mine, 1, 0);
    return 1;
}

static int os_spawn(HState *s, const char *cwd, HProc *p, int capture) {
    if (!w_find(s, s->argv[0])) return 0;
    h_i64 end = s->path.len;
    while (end > 0 && (s->path.at[end - 1] == ' ' || s->path.at[end - 1] == '.')) end--;
    char saved = s->path.at[end];
    s->path.at[end] = 0;
    int batch = end >= 4 && (w_is(s->path.at + end - 4, ".bat") || w_is(s->path.at + end - 4, ".cmd"));
    s->path.at[end] = saved;

    h_w *app = 0, *line = 0, *dir = 0;
    int ok = h_set(s, &s->cmd, "", 0);
    if (batch) {
        for (const char *c = s->path.at; *c; c++)
            if (*c == '"' || *c == '\r' || *c == '\n') ok = 0;
        ok = ok && w_system(s, 1) && h_puts(s, &s->other, "\\cmd.exe");
        if (ok) app = w_wide(s, s->other.at);
        h_puts(s, &s->cmd, "cmd.exe /e:ON /v:OFF /d /c \"");
        ok = ok && w_batch(s, s->path.at);
        for (h_i64 i = 1; ok && i < s->argc; i++) {
            h_put(s, &s->cmd, " ", 1);
            ok = w_batch(s, s->argv[i]);
        }
        h_put(s, &s->cmd, "\"", 1);
    } else {
        app = w_wide(s, s->path.at);
        h_put(s, &s->cmd, "\"", 1);
        h_puts(s, &s->cmd, s->argv[0]);
        h_put(s, &s->cmd, "\"", 1);
        for (h_i64 i = 1; i < s->argc; i++) {
            h_put(s, &s->cmd, " ", 1);
            w_quote(s, s->argv[i]);
        }
    }
    if (ok && app) line = w_wide(s, s->cmd.at);
    if (*cwd) dir = w_wide(s, cwd);
    ok = ok && app && line && (!*cwd || dir);

    WSec sec;
    sec.size = sizeof sec;
    sec.descriptor = 0;
    sec.inherit = 1;
    h_p mine[3] = {W_BAD, W_BAD, W_BAD}, theirs[3] = {W_BAD, W_BAD, W_BAD};
    if (ok) {
        ok = w_pipe(s, &sec, &mine[1], &theirs[1], 0);
        if (ok && capture) {
            static const h_w nul[] = {'N', 'U', 'L', 0};
            theirs[0] = theirs[2] = API(CreateFileW)(nul, 0xc0000000u, 3, &sec, 3, 0, 0);
            ok = theirs[0] != W_BAD;
        } else if (ok) {
            ok = w_pipe(s, &sec, &mine[0], &theirs[0], 1) && w_pipe(s, &sec, &mine[2], &theirs[2], 0);
        }
    }
    WStart start;
    WInfo info;
    for (h_u64 i = 0; i < sizeof start; i++) ((volatile char *)&start)[i] = 0;
    start.size = sizeof start;
    start.flags = 0x100;
    start.in = theirs[0];
    start.out = theirs[1];
    start.err = theirs[2];
    ok = ok && API(CreateProcessW)(app, line, 0, 0, 1, 0x400, 0, dir, &start, &info);
    os_close(s, (h_i64)theirs[0]);
    os_close(s, (h_i64)theirs[1]);
    if (!capture) os_close(s, (h_i64)theirs[2]);
    if (app) os_free(s, app, 0);
    if (line) os_free(s, line, 0);
    if (dir) os_free(s, dir, 0);
    if (!ok) {
        for (int i = 0; i < 3; i++) os_close(s, (h_i64)mine[i]);
        return 0;
    }
    API(CloseHandle)(info.thread);
    p->pid = (h_i64)info.process;
    p->input = (h_i64)mine[0];
    p->out.fd = (h_i64)mine[1];
    p->err.fd = (h_i64)mine[2];
    return 1;
}

static int os_wait(HState *s, HProc *p, int block) {
    if (p->ended) return 1;
    h_u32 r = API(WaitForSingleObject)((h_p)p->pid, block ? 0xffffffffu : 0);
    if (r == 258) return 0;
    h_u32 code = 0;
    p->ended = 1;
    p->status = r == 0 && API(GetExitCodeProcess)((h_p)p->pid, &code) ? (h_i64)(int)code : -1;
    return 1;
}

static void os_kill(HState *s, HProc *p) { API(TerminateProcess)((h_p)p->pid, 1); }
static void os_release(HState *s, HProc *p) { API(CloseHandle)((h_p)p->pid); }
#endif

/* ================================================================ entry */

#ifdef HOST_LIBC
static HState *host_state;

int64_t mikasa_rt_host_op(int64_t code, int64_t a, int64_t b, const char *text) {
    if (!host_state && !(host_state = calloc(1, sizeof(HState)))) stop("out of memory");
    return host_op(host_state, code, a, b, text, text_size(text));
}

const char *mikasa_rt_host_text(void) {
    if (!host_state || host_state->out.len == 0) return no_text.bytes;
    char *text = text_new(host_state->out.len);
    memcpy(text, host_state->out.at, (size_t)host_state->out.len);
    return text;
}
#else
/* slot: initial stack, state, record for host_text, LoadLibraryExA, GetProcAddress */
__attribute__((used, section(".text.entry")))
h_i64 host_entry(h_i64 *slot, h_i64 *args) {
    HState *s = (HState *)slot[1];
    if (!s) {
#ifdef HOST_WINDOWS
        typedef h_p(W * Load)(const char *, h_p, h_u32);
        typedef h_p(W * Find)(h_p, const char *);
        typedef h_p(W * Alloc)(h_p, h_u64, h_u32, h_u32);
        h_p kernel = ((Load)slot[3])("kernel32.dll", 0, 0x800);
        Find find = (Find)slot[4];
        s = ((Alloc)find(kernel, "VirtualAlloc"))(0, sizeof(HState), 0x3000, 4);
        if (!s) __builtin_trap();
        static const char names[] = W_API(W_NAME);
        const char *name = names;
        for (int i = 0; *name; i++, name += h_len(name) + 1)
            if (!(s->os[i] = find(kernel, name))) __builtin_trap();
        s->os[40] = API(GetProcessHeap)();
#else
        s = os_alloc(0, sizeof(HState));
        if (!s) __builtin_trap();
        s->stack = (h_i64 *)slot[0];
#endif
        slot[1] = (h_i64)s;
    }
    const char *text = (const char *)args[-3];
    h_u32 n = (h_u8)text[0] | (h_u8)text[1] << 8 | (h_u8)text[2] << 16 | (h_u32)(h_u8)text[3] << 24;
    h_i64 r = host_op(s, args[0], args[-1], args[-2], text + 4, n);
    /* The record borrows the eight bytes reserved after the contents. */
    slot[2] = 0;
    if (s->out.len > 0) {
        char *rec = s->out.at;
        h_i64 len = s->out.len;
        for (h_i64 i = len - 1; i >= 0; i--) rec[i + 4] = rec[i];
        for (int i = 0; i < 4; i++) rec[i] = (char)(len >> (8 * i));
        s->out.len = 0;
        slot[2] = (h_i64)rec;
    }
    return r;
}
#endif
