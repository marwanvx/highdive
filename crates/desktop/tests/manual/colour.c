// Isolated Xvfb fixture. Read only the window we created.
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <pipewire/pipewire.h>
#include <spa/param/video/format-utils.h>
#include <stdio.h>
#include <unistd.h>

static struct pw_stream *stream;
static Display *display;
static Window window;

static void paint(void *unused, int fd, uint32_t mask) {
    char c;
    if (read(fd, &c, 1) != 1) exit(0);
    XSetWindowBackground(display, window, c == 'r' ? 0xff0000 : 0x0000ff);
    XClearWindow(display, window);
    XFlush(display);
}

static void tick(void *unused, uint64_t count) {
    static bool announced;
    if (!announced && pw_stream_get_state(stream, NULL) == PW_STREAM_STATE_PAUSED) {
        printf("%u\n", pw_stream_get_node_id(stream));
        fflush(stdout);
        announced = true;
    }
    if (pw_stream_get_state(stream, NULL) == PW_STREAM_STATE_STREAMING)
        pw_stream_trigger_process(stream);
}

static void process(void *unused) {
    static unsigned seq;
    struct pw_buffer *b = pw_stream_dequeue_buffer(stream);
    if (!b) return;
    struct spa_data *d = b->buffer->datas;
    struct spa_meta_header *h = spa_buffer_find_meta_data(b->buffer, SPA_META_Header, sizeof(*h));
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    XImage *img = XGetImage(display, window, 0, 0, 800, 600, AllPlanes, ZPixmap);
    if (!img || !h || !d->data || d->maxsize < 800*600*4 || img->bytes_per_line != 3200)
        exit(1);
    memcpy(d->data, img->data, 800*600*4);
    XDestroyImage(img);
    *h = (struct spa_meta_header){ .seq = ++seq, .pts = SPA_TIMESPEC_TO_NSEC(&t) };
    *d->chunk = (struct spa_chunk){ .size = 800*600*4, .stride = 3200 };
    pw_stream_queue_buffer(stream, b);
}

static void param(void *unused, uint32_t id, const struct spa_pod *p) {
    if (!p || id != SPA_PARAM_Format) return;
    uint8_t bytes[1024];
    struct spa_pod_builder b = SPA_POD_BUILDER_INIT(bytes, sizeof(bytes));
    const struct spa_pod *params[] = {
        spa_pod_builder_add_object(&b, SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers,
            SPA_PARAM_BUFFERS_size, SPA_POD_Int(800*600*4),
            SPA_PARAM_BUFFERS_stride, SPA_POD_Int(3200)),
        spa_pod_builder_add_object(&b, SPA_TYPE_OBJECT_ParamMeta, SPA_PARAM_Meta,
            SPA_PARAM_META_type, SPA_POD_Id(SPA_META_Header),
            SPA_PARAM_META_size, SPA_POD_Int(sizeof(struct spa_meta_header)))
    };
    pw_stream_update_params(stream, params, 2);
}

int main(void) {
    display = XOpenDisplay(NULL);
    if (!display) return 1;
    window = XCreateSimpleWindow(display, DefaultRootWindow(display), 0, 0, 800, 600, 0, 0, 0);
    XMapWindow(display, window);
    XSync(display, False);
    pw_init(NULL, NULL);
    struct pw_main_loop *main = pw_main_loop_new(NULL);
    struct pw_loop *loop = pw_main_loop_get_loop(main);
    static const struct pw_stream_events events = {
        PW_VERSION_STREAM_EVENTS, .process = process, .param_changed = param
    };
    stream = pw_stream_new_simple(loop, "colour-test",
        pw_properties_new(PW_KEY_MEDIA_CLASS, "Video/Source", NULL), &events, NULL);
    uint8_t bytes[1024];
    struct spa_pod_builder b = SPA_POD_BUILDER_INIT(bytes, sizeof(bytes));
    struct spa_video_info_raw info = {
        .format = SPA_VIDEO_FORMAT_BGRx, .size = {800,600}, .framerate = {30,1}
    };
    const struct spa_pod *format = spa_format_video_raw_build(&b, SPA_PARAM_EnumFormat, &info);
    pw_stream_connect(stream, PW_DIRECTION_OUTPUT, PW_ID_ANY,
        PW_STREAM_FLAG_DRIVER | PW_STREAM_FLAG_MAP_BUFFERS, &format, 1);
    pw_loop_add_io(loop, STDIN_FILENO, SPA_IO_IN, false, paint, NULL);
    struct spa_source *timer = pw_loop_add_timer(loop, tick, NULL);
    struct timespec period = { .tv_nsec = 33333333 };
    pw_loop_update_timer(loop, timer, &period, &period, false);
    pw_main_loop_run(main);
}
