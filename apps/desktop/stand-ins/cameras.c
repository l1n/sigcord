// Cameras that aren't there, for the tests and the shots on a machine with
// none (src/webcam/stand_in.rs builds and loads it): an LD_PRELOAD library
// that answers for /dev/video* as V4L2 drivers do, written against the
// kernel's own header, so our reading of that header is checked too. It's
// loaded only into those runs, never the app.
//
// SG_CAMERAS: a folder with a file for each camera, named video0, video1...
// (what listing /dev shows). A file's words say what the camera is:
//   card=NAME      its name (_ for spaces)
//   YUYV:1280x720@30, NV12:640x480@30+64, MJPG:64x48@30 ...
//                  a mode; +N: N spare bytes at the end of each row
//   meta           no picture, only metadata (a webcam's second file)
// and, read again as things happen, what's wrong with it:
//   busy denied unplugged dark cut errors
// SG_CAMERAS_JPEG: the frame an MJPG mode gives. What's done to the
// cameras is written to the folder's `log`, a line each.
//
// The picture: red, green, blue and white corners.
#define _GNU_SOURCE
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/videodev2.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/timerfd.h>
#include <unistd.h>

#define MODES 16
#define BUFFERS 4
struct mode { uint32_t fourcc, w, h, fps, pad; };
struct cam {
  int used, fd, number, meta, on, mem;
  char card[32];
  struct mode modes[MODES];
  int n_modes;
  struct v4l2_pix_format pix;
  uint8_t *at;
  uint32_t each;
  int queued[BUFFERS], n_queued;
  uint32_t sequence;
};
static struct cam cams[32];

static void *real(const char *name) { return dlsym(RTLD_NEXT, name); }
static const char *folder(void) { return getenv("SG_CAMERAS"); }

static void note(struct cam *c, const char *what) {
  char path[512], line[256];
  snprintf(path, sizeof path, "%s/log", folder());
  int (*ropen)(const char *, int, ...) = real("open");
  int fd = ropen(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
  int n = snprintf(line, sizeof line, "video%d %s\n", c->number, what);
  if (fd >= 0) { (void)!write(fd, line, n); ((int (*)(int))real("close"))(fd); }
}

// The camera file's words, as they are now.
static int words(int number, char *buf, size_t size) {
  char path[512];
  snprintf(path, sizeof path, "%s/video%d", folder(), number);
  int (*ropen)(const char *, int, ...) = real("open");
  int fd = ropen(path, O_RDONLY | O_CLOEXEC);
  if (fd < 0) return -1;
  ssize_t n = read(fd, buf, size - 1);
  ((int (*)(int))real("close"))(fd);
  buf[n > 0 ? n : 0] = 0;
  return 0;
}
static int is(int number, const char *what) {
  char buf[1024], *save;
  if (words(number, buf, sizeof buf)) return !strcmp(what, "unplugged");
  for (char *w = strtok_r(buf, " \n", &save); w; w = strtok_r(NULL, " \n", &save))
    if (!strcmp(w, what)) return 1;
  return 0;
}

static struct cam *of(int fd) {
  for (int i = 0; i < 32; i++)
    if (cams[i].used && cams[i].fd == fd) return &cams[i];
  return NULL;
}

static int open_camera(int number) {
  char buf[1024], *save;
  if (words(number, buf, sizeof buf)) { errno = ENOENT; return -1; }
  if (is(number, "denied")) { errno = EACCES; return -1; }
  struct cam *c = NULL;
  for (int i = 0; i < 32 && !c; i++) if (!cams[i].used) c = &cams[i];
  if (!c) { errno = EMFILE; return -1; }
  memset(c, 0, sizeof *c);
  c->number = number;
  c->mem = -1;
  snprintf(c->card, sizeof c->card, "Stand-in %d", number);
  for (char *w = strtok_r(buf, " \n", &save); w; w = strtok_r(NULL, " \n", &save)) {
    struct mode m = {0};
    char f[5];
    if (!strncmp(w, "card=", 5)) {
      snprintf(c->card, sizeof c->card, "%s", w + 5);
      for (char *p = c->card; *p; p++) if (*p == '_') *p = ' ';
    } else if (!strcmp(w, "meta")) {
      c->meta = 1;
    } else if (sscanf(w, "%4[A-Z0-9]:%ux%u@%u+%u", f, &m.w, &m.h, &m.fps, &m.pad) >= 4 && c->n_modes < MODES) {
      m.fourcc = v4l2_fourcc(f[0], f[1], f[2], f[3]);
      c->modes[c->n_modes++] = m;
    }
  }
  // Something poll() can wait on: a timer that ticks as frames come.
  c->fd = timerfd_create(CLOCK_MONOTONIC, TFD_NONBLOCK | TFD_CLOEXEC);
  c->used = 1;
  return c->fd;
}

static int number_of(const char *path) {
  int n;
  char rest;
  return folder() && path && sscanf(path, "/dev/video%d%c", &n, &rest) == 1 ? n : -1;
}
#define OPEN(name) \
  int name(const char *path, int flags, ...) { \
    va_list ap; va_start(ap, flags); int mode = va_arg(ap, int); va_end(ap); \
    int n = number_of(path); \
    if (n >= 0) return open_camera(n); \
    return ((int (*)(const char *, int, ...))real(#name))(path, flags, mode); \
  }
OPEN(open)
OPEN(open64)

DIR *opendir(const char *path) {
  DIR *(*ropendir)(const char *) = real("opendir");
  return ropendir(folder() && !strcmp(path, "/dev") ? folder() : path);
}

int close(int fd) {
  struct cam *c = of(fd);
  if (c) {
    if (c->pix.width) note(c, "closed");
    if (c->mem >= 0) ((int (*)(int))real("close"))(c->mem);
    c->used = 0;
  }
  return ((int (*)(int))real("close"))(fd);
}

static void *map(const char *name, void *at, size_t len, int prot, int flags, int fd, off_t off) {
  struct cam *c = of(fd);
  void *(*rmmap)(void *, size_t, int, int, int, off_t) = real(name);
  return rmmap(at, len, prot, flags, c ? c->mem : fd, off);
}
void *mmap(void *at, size_t len, int prot, int flags, int fd, off_t off) { return map("mmap", at, len, prot, flags, fd, off); }
void *mmap64(void *at, size_t len, int prot, int flags, int fd, off_t off) { return map("mmap64", at, len, prot, flags, fd, off); }

// Red, green, blue, white as Y, U, V (BT.601, video's range).
static const uint8_t YUV[4][3] = {{81, 90, 240}, {145, 54, 34}, {41, 240, 110}, {235, 128, 128}};
static const uint8_t *corner(struct cam *c, uint32_t x, uint32_t y) { return YUV[(x >= c->pix.width / 2) + 2 * (y >= c->pix.height / 2)]; }

// Paint one frame; its length in bytes.
static uint32_t paint(struct cam *c, uint8_t *p) {
  uint32_t w = c->pix.width, h = c->pix.height, s = c->pix.bytesperline;
  memset(p, 0xEE, c->each);
  switch (c->pix.pixelformat) {
    case V4L2_PIX_FMT_YUYV:
      for (uint32_t y = 0; y < h; y++)
        for (uint32_t x = 0; x < w; x += 2) {
          const uint8_t *k = corner(c, x, y);
          uint8_t *q = p + y * s + x * 2;
          q[0] = q[2] = k[0]; q[1] = k[1]; q[3] = k[2];
        }
      return s * h;
    case V4L2_PIX_FMT_NV12:
      for (uint32_t y = 0; y < h; y++)
        for (uint32_t x = 0; x < w; x++) p[y * s + x] = corner(c, x, y)[0];
      for (uint32_t y = 0; y < h / 2; y++)
        for (uint32_t x = 0; x < w / 2; x++) {
          const uint8_t *k = corner(c, x * 2, y * 2);
          uint8_t *q = p + (h + y) * s + x * 2;
          q[0] = k[1]; q[1] = k[2];
        }
      return s * h * 3 / 2;
    case V4L2_PIX_FMT_MJPEG: {
      int (*ropen)(const char *, int, ...) = real("open");
      int fd = ropen(getenv("SG_CAMERAS_JPEG"), O_RDONLY | O_CLOEXEC);
      ssize_t n = fd < 0 ? 0 : read(fd, p, c->each);
      if (fd >= 0) ((int (*)(int))real("close"))(fd);
      return n > 0 ? n : 0;
    }
  }
  return 0;
}

static void tick(struct cam *c, int on) {
  long ns = on ? 1000000000L / 30 : 0;
  struct itimerspec t = {{0, ns}, {0, ns}};
  timerfd_settime(c->fd, 0, &t, NULL);
}

static int fail(int e) { errno = e; return -1; }

static int answer(struct cam *c, unsigned long request, void *arg) {
  if (is(c->number, "unplugged")) return fail(ENODEV);
  switch (request) {
    case VIDIOC_QUERYCAP: {
      struct v4l2_capability *a = arg;
      memset(a, 0, sizeof *a);
      strcpy((char *)a->driver, "stand-in");
      memcpy(a->card, c->card, sizeof a->card);
      snprintf((char *)a->bus_info, sizeof a->bus_info, "usb-stand-in-%d", c->number);
      a->device_caps = V4L2_CAP_STREAMING | (c->meta ? V4L2_CAP_META_CAPTURE : V4L2_CAP_VIDEO_CAPTURE);
      // The whole device's, metadata file or not.
      a->capabilities = V4L2_CAP_DEVICE_CAPS | V4L2_CAP_STREAMING | V4L2_CAP_META_CAPTURE | V4L2_CAP_VIDEO_CAPTURE;
      return 0;
    }
    case VIDIOC_ENUM_FMT: {
      struct v4l2_fmtdesc *a = arg;
      uint32_t seen = 0;
      if (a->type != V4L2_BUF_TYPE_VIDEO_CAPTURE || c->meta) return fail(EINVAL);
      for (int i = 0; i < c->n_modes; i++) {
        int first = 1;
        for (int j = 0; j < i; j++) first &= c->modes[j].fourcc != c->modes[i].fourcc;
        if (first && seen++ == a->index) { a->pixelformat = c->modes[i].fourcc; return 0; }
      }
      return fail(EINVAL);
    }
    case VIDIOC_ENUM_FRAMESIZES: {
      struct v4l2_frmsizeenum *a = arg;
      uint32_t seen = 0;
      for (int i = 0; i < c->n_modes; i++)
        if (c->modes[i].fourcc == a->pixel_format && seen++ == a->index) {
          a->type = V4L2_FRMSIZE_TYPE_DISCRETE;
          a->discrete.width = c->modes[i].w;
          a->discrete.height = c->modes[i].h;
          return 0;
        }
      return fail(EINVAL);
    }
    case VIDIOC_ENUM_FRAMEINTERVALS: {
      struct v4l2_frmivalenum *a = arg;
      for (int i = 0; i < c->n_modes; i++)
        if (c->modes[i].fourcc == a->pixel_format && c->modes[i].w == a->width && c->modes[i].h == a->height && a->index == 0) {
          a->type = V4L2_FRMIVAL_TYPE_DISCRETE;
          a->discrete.numerator = 1;
          a->discrete.denominator = c->modes[i].fps;
          return 0;
        }
      return fail(EINVAL);
    }
    case VIDIOC_G_FMT: ((struct v4l2_format *)arg)->fmt.pix = c->pix; return 0;
    case VIDIOC_S_FMT: {
      struct v4l2_format *a = arg;
      if (a->type != V4L2_BUF_TYPE_VIDEO_CAPTURE) return fail(EINVAL);
      if (is(c->number, "busy")) return fail(EBUSY);
      // Another open file of the same camera has it.
      for (int i = 0; i < 32; i++) if (cams[i].used && &cams[i] != c && cams[i].number == c->number && cams[i].on) return fail(EBUSY);
      for (int i = 0; i < c->n_modes; i++) {
        struct mode *m = &c->modes[i];
        if (m->fourcc != a->fmt.pix.pixelformat || m->w != a->fmt.pix.width || m->h != a->fmt.pix.height) continue;
        uint32_t row = m->fourcc == V4L2_PIX_FMT_YUYV ? m->w * 2 : m->fourcc == V4L2_PIX_FMT_NV12 ? m->w : 0;
        a->fmt.pix.field = V4L2_FIELD_NONE;
        a->fmt.pix.bytesperline = row ? row + m->pad : 0;
        a->fmt.pix.sizeimage = row ? (row + m->pad) * m->h * 3 / 2 : 1 << 20;
        a->fmt.pix.colorspace = V4L2_COLORSPACE_SRGB;
        a->fmt.pix.quantization = V4L2_QUANTIZATION_DEFAULT;
        c->pix = a->fmt.pix;
        char line[64];
        snprintf(line, sizeof line, "set to %.4s %ux%u", (char *)&m->fourcc, m->w, m->h);
        note(c, line);
        return 0;
      }
      return fail(EINVAL);
    }
    case VIDIOC_S_PARM: return 0;
    case VIDIOC_REQBUFS: {
      struct v4l2_requestbuffers *a = arg;
      if (a->memory != V4L2_MEMORY_MMAP) return fail(EINVAL);
      a->count = BUFFERS;
      c->each = (c->pix.sizeimage + 4095) & ~4095u;
      c->mem = memfd_create("stand-in camera", MFD_CLOEXEC);
      if (c->mem < 0 || ftruncate(c->mem, (off_t)c->each * BUFFERS)) return fail(ENOMEM);
      c->at = ((void *(*)(void *, size_t, int, int, int, off_t))real("mmap"))(NULL, (size_t)c->each * BUFFERS, PROT_READ | PROT_WRITE, MAP_SHARED, c->mem, 0);
      return 0;
    }
    case VIDIOC_QUERYBUF: {
      struct v4l2_buffer *a = arg;
      if (a->index >= BUFFERS) return fail(EINVAL);
      a->length = c->each;
      a->m.offset = a->index * c->each;
      return 0;
    }
    case VIDIOC_QBUF: {
      struct v4l2_buffer *a = arg;
      if (a->index >= BUFFERS || a->memory != V4L2_MEMORY_MMAP || a->type != V4L2_BUF_TYPE_VIDEO_CAPTURE) return fail(EINVAL);
      c->queued[c->n_queued++ % BUFFERS] = a->index;
      return 0;
    }
    case VIDIOC_STREAMON:
      if (*(int *)arg != V4L2_BUF_TYPE_VIDEO_CAPTURE) return fail(EINVAL);
      c->on = 1;
      tick(c, !is(c->number, "dark"));
      note(c, "on");
      return 0;
    case VIDIOC_STREAMOFF:
      if (c->on) note(c, "off");
      c->on = 0;
      tick(c, 0);
      return 0;
    case VIDIOC_DQBUF: {
      struct v4l2_buffer *a = arg;
      uint64_t ticks;
      if (!c->on) return fail(EINVAL);
      if (read(c->fd, &ticks, sizeof ticks) != sizeof ticks) return fail(EAGAIN);
      if (!c->n_queued) return fail(EAGAIN);
      a->index = c->queued[0];
      memmove(c->queued, c->queued + 1, sizeof c->queued - sizeof *c->queued);
      c->n_queued--;
      a->length = c->each;
      a->m.offset = a->index * c->each;
      a->bytesused = paint(c, c->at + a->m.offset);
      if (is(c->number, "cut")) a->bytesused /= 2;
      if (is(c->number, "cut") || is(c->number, "errors")) note(c, "gave a bad frame");
      a->flags = is(c->number, "errors") ? V4L2_BUF_FLAG_ERROR : 0;
      a->sequence = c->sequence++;
      return 0;
    }
  }
  return fail(ENOTTY);
}

int ioctl(int fd, unsigned long request, ...) {
  va_list ap;
  va_start(ap, request);
  void *arg = va_arg(ap, void *);
  va_end(ap);
  struct cam *c = of(fd);
  if (c) return answer(c, request, arg);
  return ((int (*)(int, unsigned long, ...))real("ioctl"))(fd, request, arg);
}
