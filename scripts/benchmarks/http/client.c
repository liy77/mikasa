#include <curl/curl.h>
#include <stdio.h>
#include <string.h>

struct response {
    size_t len;
    unsigned char bytes[1024 * 1024];
};

static size_t collect(char *data, size_t size, size_t count, void *arg) {
    struct response *r = arg;
    size_t n = size * count;
    if (n > sizeof r->bytes - r->len) return 0;
    memcpy(r->bytes + r->len, data, n);
    r->len += n;
    return n;
}

int main(int argc, char **argv) {
    static struct response body;
    if ((argc != 2 && argc != 4) || curl_global_init(CURL_GLOBAL_DEFAULT)) return 1;
    long version = argc == 2 ? CURL_HTTP_VERSION_1_1 :
        (argv[2][0] == '2' ? CURL_HTTP_VERSION_2TLS : CURL_HTTP_VERSION_3ONLY);
    long expected = argc == 2 ? CURL_HTTP_VERSION_1_1 :
        (argv[2][0] == '2' ? CURL_HTTP_VERSION_2_0 : CURL_HTTP_VERSION_3);
    if (!strcmp(argv[1], "--version")) { puts(curl_version()); return 0; }
    CURL *c = curl_easy_init();
    if (!c || curl_easy_setopt(c, CURLOPT_URL, argv[1]) ||
        curl_easy_setopt(c, CURLOPT_PROXY, "") ||
        curl_easy_setopt(c, CURLOPT_HTTP_VERSION, version) ||
        curl_easy_setopt(c, CURLOPT_TIMEOUT_MS, 30000L) ||
        curl_easy_setopt(c, CURLOPT_WRITEFUNCTION, collect) ||
        curl_easy_setopt(c, CURLOPT_WRITEDATA, &body)) return 2;
    if (argc == 4 && curl_easy_setopt(c, CURLOPT_CAINFO, argv[3])) return 2;
    size_t total = 0;
    for (int i = 0; i < 1101; ++i) {
        body.len = 0;
        long status = 0;
        if (curl_easy_perform(c) ||
            curl_easy_getinfo(c, CURLINFO_RESPONSE_CODE, &status) ||
            status != 200) return 3;
        if (i == 0) {
            long negotiated = 0;
            if (curl_easy_getinfo(c, CURLINFO_HTTP_VERSION, &negotiated) || negotiated != expected) return 4;
        }
        total += body.len;
    }
    printf("%zu\n", total);
    curl_easy_cleanup(c);
    curl_global_cleanup();
}
