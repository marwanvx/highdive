/* A stand-in for libtranscribe in transcribe.rs's tests: the declarations are copied from
 * transcribe.h 0.6.0, so that a C compiler lays the structs out. It recognizes nothing. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

struct transcribe_model_load_params {
    uint64_t struct_size;
    int backend;
    void *device;
    bool no_mmap;
    bool metadata_only;
};
struct transcribe_session_params {
    uint64_t struct_size;
    int n_threads;
    int kv_type;
    int32_t n_ctx;
};
struct transcribe_run_params {
    uint64_t struct_size;
    int task, timestamps, pnc, itn, diarize;
    const char *language;
    const char *target_language;
    bool keep_special_tags;
    const void *family;
    int32_t spec_k_drafts;
    const char *const *vocabulary;
    int32_t n_vocabulary;
    const char *prompt;
    const char *prefix;
    int transcript_style;
};
struct transcribe_backend_init_params {
    uint64_t struct_size;
    const char *artifact_dir;
    uint32_t allowed_backends;
};
struct transcribe_capabilities {
    uint64_t struct_size;
    int32_t native_sample_rate;
    int n_languages;
    const char *const *languages;
    char rest[64];
};

static int backend, threads, mask;
static char said[512];
static const char *const languages[] = {"de", "en"};

const char *transcribe_version(void) { return VERSION; }
const char *transcribe_status_string(int status) {
    return status == 3 ? "file not found" : status == 18 ? "output truncated" : "error";
}
size_t transcribe_abi_struct_size(int which) {
    switch (which) {
    case 0: return sizeof(struct transcribe_model_load_params);
    case 1: return sizeof(struct transcribe_session_params);
    case 2: return sizeof(struct transcribe_run_params);
    case 4: return sizeof(struct transcribe_capabilities);
    case 15: return sizeof(struct transcribe_backend_init_params);
    default: return 0;
    }
}
void transcribe_log_set(void *callback, void *data) { (void)callback; (void)data; }
void transcribe_backend_init_params_init(struct transcribe_backend_init_params *p) {
    p->struct_size = sizeof(*p);
    p->allowed_backends = 0xffffffffu;
}
int transcribe_init_backends_ex(const struct transcribe_backend_init_params *p) {
    mask = (int)p->allowed_backends;
    return p->struct_size == sizeof(*p) && p->artifact_dir ? 0 : 14;
}
void transcribe_model_load_params_init(struct transcribe_model_load_params *p) {
    memset(p, 0, sizeof(*p));
    p->struct_size = sizeof(*p);
}
int transcribe_model_load_file(const char *path, const struct transcribe_model_load_params *p,
                               void **out) {
    FILE *file = fopen(path, "rb");
    if (!file) return 3;
    fclose(file);
    backend = p->backend;
    *out = &backend;
    return 0;
}
void transcribe_model_free(void *model) { (void)model; }
bool transcribe_model_supports(const void *model, int feature) {
    (void)model;
    return feature == 7;
}
void transcribe_capabilities_init(struct transcribe_capabilities *out) {
    memset(out, 0, sizeof(*out));
    out->struct_size = sizeof(*out);
}
int transcribe_model_get_capabilities(const void *model, struct transcribe_capabilities *out) {
    (void)model;
    out->n_languages = 2;
    out->languages = languages;
    return 0;
}
void transcribe_session_params_init(struct transcribe_session_params *p) {
    memset(p, 0, sizeof(*p));
    p->struct_size = sizeof(*p);
}
int transcribe_session_init(void *model, const struct transcribe_session_params *p, void **out) {
    threads = p->n_threads;
    *out = model;
    return 0;
}
void transcribe_session_free(void *session) { (void)session; }
void transcribe_run_params_init(struct transcribe_run_params *p) {
    memset(p, 0, sizeof(*p));
    p->struct_size = sizeof(*p);
    p->spec_k_drafts = -1;
}
int transcribe_run(void *session, const float *pcm, int n, const struct transcribe_run_params *p) {
    (void)session;
    if (p->struct_size != sizeof(*p) || n <= 0) return 14;
    if (pcm[0] >= 1.0f) return 18;
    snprintf(said, sizeof(said), " %s %s", backend == 1 && mask == 1 && threads > 0 ? "cpu" : "?",
             p->language ? p->language : "-");
    for (int i = 0; i < p->n_vocabulary; i++) {
        strncat(said, " ", sizeof(said) - strlen(said) - 1);
        strncat(said, p->vocabulary[i], sizeof(said) - strlen(said) - 1);
    }
    return 0;
}
const char *transcribe_full_text(const void *session) {
    (void)session;
    return said;
}
