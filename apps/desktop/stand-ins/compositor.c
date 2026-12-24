// A desktop that isn't there, for the tests and the shots of sharing a
// screen (src/screen_share/stand_in.rs builds and runs it): what a Wayland
// compositor does on PipeWire when its portal shares a screen, a stream
// that offers the picture in shared memory, written against PipeWire's own
// headers, so our reading of them is checked too.
//
// It also links whoever asks for the picture, as a session manager does on
// a real desktop, since the tests' PipeWire has none.
//
//   compositor WIDTH HEIGHT
//
// says "node N", its stream, then takes lines on stdin:
//   crop X Y W H   the picture is that part of the buffer (a window's)
//   still          nothing changes any more: no frames
//   moving         and again they come
//   frame          one more frame, though it's still
//   size W H       the screen's size changes
// and ends with its stdin. The picture: red, green, blue, white corners,
// of the cropped part; around it 0xEE.
#include <pipewire/pipewire.h>
#include <spa/param/video/format-utils.h>
#include <spa/pod/builder.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#define PAD 64  // spare bytes at the end of each row
#define PORTS 32

struct port { uint32_t id, node; int out; };
static struct app {
  struct pw_main_loop *loop;
  struct pw_core *core;
  struct pw_registry *registry;
  struct pw_stream *stream;
  struct spa_source *timer;
  uint32_t w, h, bw, bh;  // offered, and what the buffers now are
  int32_t cx, cy;
  uint32_t cw, ch;
  int still, streaming, said;
  struct port ports[PORTS];
  int n_ports;
  uint32_t linked[PORTS];
  int n_linked;
} app;

static const struct spa_pod *format(struct spa_pod_builder *b) {
  return spa_pod_builder_add_object(b, SPA_TYPE_OBJECT_Format, SPA_PARAM_EnumFormat,
    SPA_FORMAT_mediaType, SPA_POD_Id(SPA_MEDIA_TYPE_video),
    SPA_FORMAT_mediaSubtype, SPA_POD_Id(SPA_MEDIA_SUBTYPE_raw),
    SPA_FORMAT_VIDEO_format, SPA_POD_Id(SPA_VIDEO_FORMAT_BGRx),
    SPA_FORMAT_VIDEO_size, SPA_POD_Rectangle(&SPA_RECTANGLE(app.w, app.h)),
    // As desktops offer it: whenever something changes, at most so often.
    SPA_FORMAT_VIDEO_framerate, SPA_POD_Fraction(&SPA_FRACTION(0, 1)),
    SPA_FORMAT_VIDEO_maxFramerate, SPA_POD_CHOICE_RANGE_Fraction(&SPA_FRACTION(60, 1), &SPA_FRACTION(1, 1), &SPA_FRACTION(60, 1)));
}

static void on_param(void *data, uint32_t id, const struct spa_pod *param) {
  struct spa_video_info_raw info;
  uint8_t buf[1024];
  struct spa_pod_builder b = SPA_POD_BUILDER_INIT(buf, sizeof buf);
  const struct spa_pod *params[2];
  if (id != SPA_PARAM_Format || !param) return;
  spa_zero(info);
  if (spa_format_video_raw_parse(param, &info) < 0) { fprintf(stderr, "a format it can't read\n"); return; }
  app.bw = info.size.width;
  app.bh = info.size.height;
  params[0] = spa_pod_builder_add_object(&b, SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers,
    SPA_PARAM_BUFFERS_buffers, SPA_POD_CHOICE_RANGE_Int(4, 2, 8),
    SPA_PARAM_BUFFERS_blocks, SPA_POD_Int(1),
    SPA_PARAM_BUFFERS_size, SPA_POD_Int((app.bw * 4 + PAD) * app.bh),
    SPA_PARAM_BUFFERS_stride, SPA_POD_Int(app.bw * 4 + PAD),
    SPA_PARAM_BUFFERS_dataType, SPA_POD_CHOICE_FLAGS_Int(1 << SPA_DATA_MemFd));
  params[1] = spa_pod_builder_add_object(&b, SPA_TYPE_OBJECT_ParamMeta, SPA_PARAM_Meta,
    SPA_PARAM_META_type, SPA_POD_Id(SPA_META_VideoCrop),
    SPA_PARAM_META_size, SPA_POD_Int(sizeof(struct spa_meta_region)));
  pw_stream_update_params(app.stream, params, 2);
}

static void on_process(void *data) {
  struct pw_buffer *pb = pw_stream_dequeue_buffer(app.stream);
  if (!pb) return;
  struct spa_data *d = &pb->buffer->datas[0];
  uint32_t stride = app.bw * 4 + PAD;
  if (!d->data || d->maxsize < stride * app.bh) { pw_stream_queue_buffer(app.stream, pb); return; }
  struct spa_meta_region *crop = spa_buffer_find_meta_data(pb->buffer, SPA_META_VideoCrop, sizeof *crop);
  int32_t x0 = app.cw ? app.cx : 0, y0 = app.cw ? app.cy : 0;
  uint32_t w = app.cw ? app.cw : app.bw, h = app.cw ? app.ch : app.bh;
  static const uint32_t colours[4] = {0x00ff0000, 0x0000ff00, 0x000000ff, 0x00ffffff};
  memset(d->data, 0xEE, stride * app.bh);
  for (uint32_t y = 0; y < h && y0 + y < app.bh; y++) {
    uint32_t *row = SPA_PTROFF(d->data, (y0 + y) * stride, uint32_t);
    for (uint32_t x = 0; x < w && x0 + x < app.bw; x++) row[x0 + x] = colours[(x >= w / 2) + 2 * (y >= h / 2)];
  }
  if (crop) crop->region = SPA_REGION(x0, y0, w, h);
  else if (app.cw) fprintf(stderr, "nobody asked for the crop\n");
  d->chunk->offset = 0;
  d->chunk->stride = stride;
  d->chunk->size = stride * app.bh;
  d->chunk->flags = 0;
  pw_stream_queue_buffer(app.stream, pb);
}

static void on_state(void *data, enum pw_stream_state old, enum pw_stream_state state, const char *error) {
  app.streaming = state == PW_STREAM_STATE_STREAMING;
  fprintf(stderr, "%s%s%s\n", pw_stream_state_as_string(state), error ? ": " : "", error ? error : "");
  if (state == PW_STREAM_STATE_PAUSED && !app.said) {
    app.said = 1;
    printf("node %u\n", pw_stream_get_node_id(app.stream));
    fflush(stdout);
  }
}

static const struct pw_stream_events stream_events = {
  PW_VERSION_STREAM_EVENTS, .param_changed = on_param, .process = on_process, .state_changed = on_state,
};

static void link_all(void) {
  uint32_t me = pw_stream_get_node_id(app.stream), out = SPA_ID_INVALID;
  for (int i = 0; i < app.n_ports; i++) if (app.ports[i].node == me && app.ports[i].out) out = app.ports[i].id;
  if (out == SPA_ID_INVALID) return;
  for (int i = 0; i < app.n_ports; i++) {
    int done = app.ports[i].out;
    for (int j = 0; j < app.n_linked; j++) done |= app.linked[j] == app.ports[i].id;
    if (done || app.n_linked == PORTS) continue;
    app.linked[app.n_linked++] = app.ports[i].id;
    char v[4][16];
    snprintf(v[0], 16, "%u", me); snprintf(v[1], 16, "%u", out);
    snprintf(v[2], 16, "%u", app.ports[i].node); snprintf(v[3], 16, "%u", app.ports[i].id);
    struct pw_properties *p = pw_properties_new(PW_KEY_LINK_OUTPUT_NODE, v[0], PW_KEY_LINK_OUTPUT_PORT, v[1],
                                                PW_KEY_LINK_INPUT_NODE, v[2], PW_KEY_LINK_INPUT_PORT, v[3], NULL);
    pw_core_create_object(app.core, "link-factory", PW_TYPE_INTERFACE_Link, PW_VERSION_LINK, &p->dict, 0);
    pw_properties_free(p);
  }
}

static void on_global(void *data, uint32_t id, uint32_t perms, const char *type, uint32_t version, const struct spa_dict *props) {
  if (strcmp(type, PW_TYPE_INTERFACE_Port) || !props || app.n_ports == PORTS) return;
  const char *node = spa_dict_lookup(props, PW_KEY_NODE_ID), *dir = spa_dict_lookup(props, PW_KEY_PORT_DIRECTION);
  if (!node || !dir) return;
  app.ports[app.n_ports++] = (struct port){id, atoi(node), !strcmp(dir, "out")};
  link_all();
}
static void on_global_gone(void *data, uint32_t id) {
  for (int i = 0; i < app.n_ports; i++) if (app.ports[i].id == id) { app.ports[i] = app.ports[--app.n_ports]; break; }
  for (int j = 0; j < app.n_linked; j++) if (app.linked[j] == id) { app.linked[j] = app.linked[--app.n_linked]; break; }
}
static const struct pw_registry_events registry_events = {PW_VERSION_REGISTRY_EVENTS, .global = on_global, .global_remove = on_global_gone};

static void on_tick(void *data, uint64_t expirations) {
  if (app.streaming && !app.still) pw_stream_trigger_process(app.stream);
}

static void on_line(void *data, int fd, uint32_t mask) {
  char buf[256];
  ssize_t n = read(fd, buf, sizeof buf - 1);
  if (n <= 0) { pw_main_loop_quit(app.loop); return; }
  buf[n] = 0;
  for (char *l = strtok(buf, "\n"); l; l = strtok(NULL, "\n")) {
    if (!strcmp(l, "still")) app.still = 1;
    if (!strcmp(l, "moving")) app.still = 0;
    if (!strcmp(l, "frame") && app.streaming) pw_stream_trigger_process(app.stream);
    sscanf(l, "crop %d %d %u %u", &app.cx, &app.cy, &app.cw, &app.ch);
    if (sscanf(l, "size %u %u", &app.w, &app.h) == 2) {
      uint8_t b[1024];
      struct spa_pod_builder pb = SPA_POD_BUILDER_INIT(b, sizeof b);
      const struct spa_pod *params[] = {format(&pb)};
      pw_stream_update_params(app.stream, params, 1);
    }
  }
}

int main(int argc, char **argv) {
  uint8_t buf[1024];
  struct spa_pod_builder b = SPA_POD_BUILDER_INIT(buf, sizeof buf);
  struct spa_hook hook = {0}, registry_hook = {0};
  struct timespec now = {0, 1}, every = {0, 33 * SPA_NSEC_PER_MSEC};
  if (argc != 3) return 2;
  app.w = atoi(argv[1]);
  app.h = atoi(argv[2]);
  pw_init(NULL, NULL);
  app.loop = pw_main_loop_new(NULL);
  struct pw_loop *loop = pw_main_loop_get_loop(app.loop);
  struct pw_context *context = pw_context_new(loop, NULL, 0);
  app.core = pw_context_connect(context, NULL, 0);
  if (!app.core) { fprintf(stderr, "no PipeWire to connect to\n"); return 1; }
  app.registry = pw_core_get_registry(app.core, PW_VERSION_REGISTRY, 0);
  pw_registry_add_listener(app.registry, &registry_hook, &registry_events, NULL);
  app.stream = pw_stream_new(app.core, "stand-in desktop", pw_properties_new(PW_KEY_MEDIA_CLASS, "Video/Source", PW_KEY_NODE_NAME, "stand-in-desktop", NULL));
  pw_stream_add_listener(app.stream, &hook, &stream_events, NULL);
  const struct spa_pod *params[] = {format(&b)};
  pw_stream_connect(app.stream, PW_DIRECTION_OUTPUT, PW_ID_ANY, PW_STREAM_FLAG_DRIVER | PW_STREAM_FLAG_MAP_BUFFERS, params, 1);
  app.timer = pw_loop_add_timer(loop, on_tick, NULL);
  pw_loop_update_timer(loop, app.timer, &now, &every, false);
  pw_loop_add_io(loop, 0, SPA_IO_IN | SPA_IO_HUP, false, on_line, NULL);
  pw_main_loop_run(app.loop);
  pw_stream_destroy(app.stream);
  pw_context_destroy(context);
  pw_main_loop_destroy(app.loop);
  return 0;
}
