// Wall-clock stack sampler loaded with LD_PRELOAD, for hosts without perf.
// A background thread signals every other thread of the process; each
// handler appends its stack. Sampling starts when the file named by
// SAMPLER_GATE exists and the samples go to SAMPLER_OUT at exit.
#define _GNU_SOURCE
#include <dirent.h>
#include <execinfo.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <time.h>
#include <ucontext.h>
#include <unistd.h>

#define DEPTH 48
#define MAX 200000
struct sample { int tid; int depth; void *pc[DEPTH]; };
static struct sample *samples;
static atomic_int used;
static atomic_int running = 1;
static pthread_t thread;
static int self;

static void on_signal(int sig, siginfo_t *info, void *ctx) {
    (void)sig; (void)info;
    int i = atomic_fetch_add(&used, 1);
    if (i >= MAX) return;
    samples[i].tid = syscall(SYS_gettid);
    samples[i].pc[0] = (void *)((ucontext_t *)ctx)->uc_mcontext.gregs[REG_RIP];
    samples[i].depth = 1 + backtrace(samples[i].pc + 1, DEPTH - 1);
}

static void *loop(void *arg) {
    (void)arg;
    const char *gate = getenv("SAMPLER_GATE");
    self = syscall(SYS_gettid);
    struct timespec tick = {0, 200000};
    while (running && access(gate, F_OK)) nanosleep(&tick, 0);
    int tids[256], n = 0, round = 0;
    while (running) {
        if (round++ % 500 == 0) {
            n = 0;
            DIR *d = opendir("/proc/self/task");
            struct dirent *e;
            while (d && (e = readdir(d)) && n < 256) {
                int t = atoi(e->d_name);
                if (t > 0 && t != self) tids[n++] = t;
            }
            if (d) closedir(d);
        }
        for (int i = 0; i < n; i++) syscall(SYS_tgkill, getpid(), tids[i], SIGPROF);
        nanosleep(&tick, 0);
    }
    return 0;
}

__attribute__((constructor)) static void start(void) {
    if (!getenv("SAMPLER_OUT") || !getenv("SAMPLER_GATE")) return;
    samples = calloc(MAX, sizeof *samples);
    void *warm[4];
    backtrace(warm, 4);
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = on_signal;
    sa.sa_flags = SA_SIGINFO | SA_RESTART;
    sigaction(SIGPROF, &sa, 0);
    pthread_create(&thread, 0, loop, 0);
}

__attribute__((destructor)) static void stop(void) {
    if (!samples) return;
    running = 0;
    pthread_join(thread, 0);
    FILE *out = fopen(getenv("SAMPLER_OUT"), "w");
    if (!out) return;
    FILE *maps = fopen("/proc/self/maps", "r");
    char line[1024];
    while (fgets(line, sizeof line, maps)) fprintf(out, "M %s", line);
    fclose(maps);
    int n = atomic_load(&used);
    if (n > MAX) n = MAX;
    for (int i = 0; i < n; i++) {
        if (!samples[i].depth) continue;
        fprintf(out, "S %d", samples[i].tid);
        for (int j = 0; j < samples[i].depth; j++) fprintf(out, " %lx", (unsigned long)samples[i].pc[j]);
        fputc('\n', out);
    }
    fclose(out);
}
