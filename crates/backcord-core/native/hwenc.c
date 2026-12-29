/* Hardware encoding for Go Live, through FFmpeg's encoders in
 * vendor/ffmpeg-src: NVIDIA's NVENC, then AMD's AMF on Windows and VA-API
 * (AMD and Intel) on Linux.
 * The same interface as h264.c, so Rust drives both alike: I420 frames in,
 * Annex B access units out, each NAL unit after a start code. Opening tries
 * each encoder in turn and says which one opened, or why none did.
 *
 * Settings, as measured on screen recordings and games
 * (docs/discord/go-live.md):
 * low-latency tuning, no B-frames, a frame out for each frame in, the
 * bitrate capped over half a second without padding a calm screen, H264's
 * Main profile, and parameter sets before each IDR. A camera (docs/voice.md)
 * gets a slower preset with spatial adaptive quantization, which keeps
 * faces and walls from going blocky. */
#define _POSIX_C_SOURCE 200809L
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#ifdef __linux__
#include <unistd.h>
#endif

#include "libavcodec/avcodec.h"
#include "libavutil/hwcontext.h"
#include "libavutil/opt.h"
#include "libavutil/time.h"

/* The codecs, as Rust numbers them. */
enum { CODEC_H264, CODEC_HEVC, CODEC_AV1 };

struct backcord_hwenc {
  AVCodecContext *codec;
  /* VA-API's device, and the frame its encoder reads, on the GPU. */
  AVBufferRef *device;
  AVFrame *surface;
  /* The frame handed over, in memory: for NVENC the caller's own I420
   * planes, lent for the length of a call; for VA-API and AMF a buffer of
   * NV12 the planes are copied into. */
  AVFrame *frame;
  int lends;
  /* The caller's planes are still referred to somewhere in FFmpeg; and they
   * were when a call ended, after which this encoder takes no other. */
  int lent, failed;
  AVPacket *packet;
  int64_t index;
  /* AMF hands a frame back a little after taking it, and is polled for it. */
  int poll;
};

/* FFmpeg's first error on this thread since it was cleared, for saying why
 * an encoder didn't open: the cause, where later ones only say what failed
 * because of it. */
static _Thread_local char first_error[160];

static void keep_error(void *context, int level, const char *format, va_list args) {
  (void)context;
  if (level > AV_LOG_ERROR || first_error[0]) return;
  vsnprintf(first_error, sizeof first_error, format, args);
  size_t length = strlen(first_error);
  if (length && first_error[length - 1] == '\n') first_error[length - 1] = 0;
}

/* VBR never above the target over a second's buffer: the target is what
 * the uplink carries. NVENC's VBR, let peak a quarter above it, measured
 * 1.3 times the target on a camera (docs/voice.md). */
static void set_rate(AVCodecContext *codec, unsigned kbps) {
  codec->bit_rate = (int64_t)kbps * 1000;
  codec->rc_max_rate = (int64_t)kbps * 1000;
  codec->rc_buffer_size = (int)(kbps * 1000);
}

static void close_encoder(struct backcord_hwenc *h) {
  avcodec_free_context(&h->codec);
  av_frame_free(&h->surface);
  av_frame_free(&h->frame);
  av_packet_free(&h->packet);
  av_buffer_unref(&h->device);
}

/* A render node for VA-API, and the libva driver for it. */
struct va_device {
  const char *path, *driver;
};

/* VA-API's device and a pool of NV12 surfaces for the encoder to read. */
static int open_vaapi(struct backcord_hwenc *h, AVCodecContext *codec, struct va_device device) {
  AVDictionary *options = NULL;
  av_dict_set(&options, "driver", device.driver, 0);
  int ret = av_hwdevice_ctx_create(&h->device, AV_HWDEVICE_TYPE_VAAPI, device.path, options, 0);
  av_dict_free(&options);
  if (ret < 0) return ret;
  AVBufferRef *frames = av_hwframe_ctx_alloc(h->device);
  if (!frames) return AVERROR(ENOMEM);
  AVHWFramesContext *pool = (AVHWFramesContext *)frames->data;
  pool->format = AV_PIX_FMT_VAAPI;
  pool->sw_format = AV_PIX_FMT_NV12;
  pool->width = codec->width;
  pool->height = codec->height;
  pool->initial_pool_size = 2;
  ret = av_hwframe_ctx_init(frames);
  if (ret >= 0) codec->hw_frames_ctx = av_buffer_ref(frames);
  av_buffer_unref(&frames);
  if (ret < 0) return ret;
  h->surface = av_frame_alloc();
  return h->surface ? 0 : AVERROR(ENOMEM);
}

static int open_encoder(struct backcord_hwenc *h, const AVCodec *found, struct va_device device,
                        unsigned codec_id, unsigned width, unsigned height, unsigned fps,
                        unsigned kbps, unsigned bt709, unsigned camera, unsigned keyint) {
  int vaapi = device.path != NULL, amf = strstr(found->name, "_amf") != NULL;
  AVCodecContext *codec = h->codec = avcodec_alloc_context3(found);
  if (!codec) return AVERROR(ENOMEM);
  codec->width = (int)width;
  codec->height = (int)height;
  codec->time_base = (AVRational){1, (int)fps};
  codec->framerate = (AVRational){(int)fps, 1};
  /* A keyframe at least this often (encode.rs's keyframe_interval); a new
   * viewer, or one who lost a packet, asks for one at once. */
  codec->gop_size = keyint ? (int)keyint : (int)fps * 6;
  codec->max_b_frames = 0;
  codec->pix_fmt = vaapi ? AV_PIX_FMT_VAAPI : amf ? AV_PIX_FMT_NV12 : AV_PIX_FMT_YUV420P;
  /* The colours the pixels were converted with, BT.601's or BT.709's. */
  codec->color_primaries = bt709 ? AVCOL_PRI_BT709 : AVCOL_PRI_SMPTE170M;
  codec->color_trc = bt709 ? AVCOL_TRC_BT709 : AVCOL_TRC_SMPTE170M;
  codec->colorspace = bt709 ? AVCOL_SPC_BT709 : AVCOL_SPC_SMPTE170M;
  codec->color_range = AVCOL_RANGE_MPEG;
  set_rate(codec, kbps);
  if (codec_id == CODEC_H264) codec->profile = AV_PROFILE_H264_MAIN;
  void *options = codec->priv_data;
  int ret = 0;
  if (vaapi) {
    av_opt_set(options, "rc_mode", "VBR", 0);
    av_opt_set_int(options, "async_depth", 1, 0);
    ret = open_vaapi(h, codec, device);
    if (ret < 0) return ret;
  } else if (amf) {
    /* Or FFmpeg holds each frame's packet back until the next frame. */
    codec->flags |= AV_CODEC_FLAG_LOW_DELAY;
    av_opt_set(options, "usage", "lowlatency", 0);
    av_opt_set(options, "quality", "balanced", 0);
    /* Variance-based adaptive quantization, AMF's spatial AQ. */
    if (camera && codec_id != CODEC_AV1) av_opt_set_int(options, "vbaq", 1, 0);
    av_opt_set(options, "rc", "vbr_peak", 0);
    av_opt_set_int(options, "enforce_hrd", 1, 0);
    av_opt_set_int(options, "filler_data", 0, 0);
    av_opt_set_int(options, "async_depth", 1, 0);
    av_opt_set_int(options, "forced_idr", 1, 0);
    av_opt_set_int(options, "aud", 0, 0);
    if (codec_id == CODEC_AV1) {
      av_opt_set(options, "latency", "real_time", 0);
      av_opt_set(options, "header_insertion_mode", "frame", 0);
      av_opt_set_int(options, "bf", 0, 0);
    } else {
      av_opt_set_int(options, "latency", 1, 0);
    }
    if (codec_id == CODEC_HEVC) av_opt_set(options, "header_insertion_mode", "idr", 0);
    if (codec_id == CODEC_H264) {
      av_opt_set(options, "profile", "main", 0);
      av_opt_set_int(options, "bf", 0, 0);
      av_opt_set_int(options, "header_spacing", codec->gop_size, 0);
    }
    h->poll = 1;
  } else {
    /* A camera's few pixels a second take p5's slower search; spatial AQ
     * spends a face's bits where noise would take them. */
    av_opt_set(options, "preset", camera ? "p5" : "p4", 0);
    if (camera) {
      av_opt_set_int(options, "spatial-aq", 1, 0);
      av_opt_set_int(options, "aq-strength", 8, 0);
    }
    av_opt_set(options, "tune", "ll", 0);
    av_opt_set(options, "rc", "vbr", 0);
    av_opt_set_int(options, "zerolatency", 1, 0);
    av_opt_set_int(options, "delay", 0, 0);
    av_opt_set_int(options, "forced-idr", 1, 0);
    if (codec_id == CODEC_H264) av_opt_set(options, "profile", "main", 0);
  }
  ret = avcodec_open2(codec, found, NULL);
  if (ret < 0) return ret;
  h->frame = av_frame_alloc();
  h->packet = av_packet_alloc();
  if (!h->frame || !h->packet) return AVERROR(ENOMEM);
  h->frame->format = vaapi || amf ? AV_PIX_FMT_NV12 : AV_PIX_FMT_YUV420P;
  h->frame->width = (int)width;
  h->frame->height = (int)height;
  h->lends = !vaapi && !amf;
  return h->lends ? 0 : av_frame_get_buffer(h->frame, 0);
}

/* The encoders to try for each codec, best first; each system builds in
 * those it has. */
static const char *const ENCODERS[][4] = {
    [CODEC_H264] = {"h264_nvenc", "h264_amf", "h264_vaapi", NULL},
    [CODEC_HEVC] = {"hevc_nvenc", "hevc_amf", "hevc_vaapi", NULL},
    [CODEC_AV1] = {"av1_nvenc", "av1_amf", "av1_vaapi", NULL},
};

/* The libva drivers for each kernel driver whose GPUs encode, best first.
 * Naming the driver overrides LIBVA_DRIVER_NAME, which NixOS and others
 * set to nvidia for browsers, and which would fail every other GPU. NVIDIA's
 * own VA-API driver only decodes; NVENC encodes there. */
static const char *const VA_DRIVERS[][4] = {
    {"amdgpu", "radeonsi", NULL},
    {"radeon", "r600", NULL},
    {"i915", "iHD", "i965"},
    {"xe", "iHD", NULL},
    {"virtio_gpu", "virtio_gpu", NULL},
};

/* The kernel driver of /dev/dri/renderD<128 + n>, or an empty string. */
static void kernel_driver(int n, char *name, size_t size) {
  name[0] = 0;
#ifdef __linux__
  char link[64], target[256];
  snprintf(link, sizeof link, "/sys/class/drm/renderD%d/device/driver", 128 + n);
  ssize_t length = readlink(link, target, sizeof target - 1);
  if (length <= 0) return;
  target[length] = 0;
  const char *base = strrchr(target, '/');
  base = base ? base + 1 : target;
  if (strlen(base) < size) memcpy(name, base, strlen(base) + 1);
#else
  (void)n;
  (void)size;
#endif
}

struct opening {
  unsigned codec_id, width, height, fps, kbps, bt709, camera, keyint;
  char *report;
  size_t report_size, used;
};

/* Opens `found` on `device`, or adds why it didn't open to the report. */
static struct backcord_hwenc *try_open(struct opening *o, const AVCodec *found,
                                      struct va_device device) {
  const char *name = found->name;
  char label[96];
  if (device.path)
    snprintf(label, sizeof label, "%s (%s, %s)", name, device.path + strlen("/dev/dri/"),
             device.driver);
  else
    snprintf(label, sizeof label, "%s", name);
  struct backcord_hwenc *h = av_mallocz(sizeof *h);
  if (!h) return NULL;
  first_error[0] = 0;
  int ret = open_encoder(h, found, device, o->codec_id, o->width, o->height, o->fps, o->kbps,
                         o->bt709, o->camera, o->keyint);
  if (ret >= 0) {
    snprintf(o->report, o->report_size, "%s", label);
    return h;
  }
  if (!first_error[0]) av_strerror(ret, first_error, sizeof first_error);
  if (o->used < o->report_size)
    o->used += (size_t)snprintf(o->report + o->used, o->report_size - o->used, "%s%s: %s",
                                o->used ? "; " : "", label, first_error);
  close_encoder(h);
  av_free(h);
  return NULL;
}

/* Opens the first encoder of `codec_id` that works, VA-API's on each GPU
 * that has a driver for it, and writes its name to `report`, or each one's
 * failure when none does. */
struct backcord_hwenc *backcord_hwenc_new(unsigned codec_id, unsigned width, unsigned height,
                                        unsigned fps, unsigned kbps, unsigned bt709,
                                        unsigned camera, unsigned keyint, char *report,
                                        size_t report_size) {
  if (report_size) report[0] = 0;
  if (codec_id > CODEC_AV1) return NULL;
  av_log_set_level(AV_LOG_ERROR);
  av_log_set_callback(keep_error);
  struct opening o = {codec_id, width,  height,      fps, kbps, bt709, camera,
                      keyint,   report, report_size, 0};
  for (const char *const *name = ENCODERS[codec_id]; *name; name++) {
    const AVCodec *found = avcodec_find_encoder_by_name(*name);
    if (!found) continue;
    struct backcord_hwenc *h = NULL;
    if (!strstr(*name, "_vaapi")) {
      h = try_open(&o, found, (struct va_device){NULL, NULL});
      if (h) return h;
      continue;
    }
    for (int n = 0; n < 8; n++) {
      char kernel[32], path[32];
      kernel_driver(n, kernel, sizeof kernel);
      snprintf(path, sizeof path, "/dev/dri/renderD%d", 128 + n);
      for (size_t i = 0; i < sizeof VA_DRIVERS / sizeof *VA_DRIVERS; i++) {
        if (strcmp(kernel, VA_DRIVERS[i][0])) continue;
        for (const char *const *driver = VA_DRIVERS[i] + 1; *driver; driver++) {
          h = try_open(&o, found, (struct va_device){path, *driver});
          if (h) return h;
        }
      }
    }
  }
  return NULL;
}

/* The last reference to the caller's planes went: they're the caller's to
 * free. */
static void lent_back(void *opaque, uint8_t *data) {
  (void)data;
  ((struct backcord_hwenc *)opaque)->lent = 0;
}

/* Has the frame the encoder reads be the caller's own planes, with no copy:
 * NVENC's reads them into the driver's buffer as it takes the frame. */
static int lend(struct backcord_hwenc *h, const uint8_t *y, int y_stride, const uint8_t *u,
                int u_stride, const uint8_t *v, int v_stride) {
  AVFrame *frame = h->frame;
  int format = frame->format, width = frame->width, height = frame->height;
  av_frame_unref(frame);
  frame->format = format;
  frame->width = width;
  frame->height = height;
  /* FFmpeg refers to a frame that has a buffer, and copies one that hasn't.
   * Read-only, so nothing writes there. */
  frame->buf[0] = av_buffer_create((uint8_t *)y, (size_t)y_stride * height, lent_back, h,
                                   AV_BUFFER_FLAG_READONLY);
  if (!frame->buf[0]) return AVERROR(ENOMEM);
  h->lent = 1;
  frame->data[0] = (uint8_t *)y;
  frame->data[1] = (uint8_t *)u;
  frame->data[2] = (uint8_t *)v;
  frame->linesize[0] = y_stride;
  frame->linesize[1] = u_stride;
  frame->linesize[2] = v_stride;
  return 0;
}

/* Copies an I420 picture into the frame the encoder reads: with its chroma
 * planes interleaved for VA-API's and AMF's NV12, and as it is for NVENC
 * where backcord_hwenc_copies asked for that. */
static int fill(struct backcord_hwenc *h, const uint8_t *y, int y_stride, const uint8_t *u,
                int u_stride, const uint8_t *v, int v_stride) {
  AVFrame *frame = h->frame;
  int ret = av_frame_make_writable(frame);
  if (ret < 0) return ret;
  int width = frame->width, height = frame->height;
  for (int row = 0; row < height; row++)
    memcpy(frame->data[0] + row * frame->linesize[0], y + row * y_stride, (size_t)width);
  for (int row = 0; row < height / 2; row++) {
    const uint8_t *u_row = u + row * u_stride, *v_row = v + row * v_stride;
    if (frame->format == AV_PIX_FMT_NV12) {
      uint8_t *uv = frame->data[1] + row * frame->linesize[1];
      for (int x = 0; x < width / 2; x++) {
        uv[2 * x] = u_row[x];
        uv[2 * x + 1] = v_row[x];
      }
    } else {
      memcpy(frame->data[1] + row * frame->linesize[1], u_row, (size_t)width / 2);
      memcpy(frame->data[2] + row * frame->linesize[2], v_row, (size_t)width / 2);
    }
  }
  return 0;
}

/* Encodes the frame in `h->frame` into `out`; see backcord_hwenc_encode. */
static long encode_frame(struct backcord_hwenc *h, int keyframe, unsigned char *out,
                         size_t capacity, int *is_key) {
  int ret;
  AVFrame *frame = h->frame;
  if (h->surface) {
    av_frame_unref(h->surface);
    ret = av_hwframe_get_buffer(h->codec->hw_frames_ctx, h->surface, 0);
    if (ret >= 0) ret = av_hwframe_transfer_data(h->surface, h->frame, 0);
    if (ret < 0) return -1;
    frame = h->surface;
  }
  frame->pts = h->index++;
  frame->pict_type = keyframe ? AV_PICTURE_TYPE_I : AV_PICTURE_TYPE_NONE;
  if (avcodec_send_frame(h->codec, frame) < 0) return -1;
  size_t size = 0;
  *is_key = 0;
  /* AMF waits a millisecond at most for each receive: polled for the
   * frame's packet for up to 100 ms, after which it comes with the next. */
  int64_t deadline = h->poll ? av_gettime_relative() + 100000 : 0;
  for (;;) {
    ret = avcodec_receive_packet(h->codec, h->packet);
    if (ret == AVERROR(EAGAIN) && !size && av_gettime_relative() < deadline) {
      /* Older drivers don't wait in AMF's receive at all. */
      av_usleep(250);
      continue;
    }
    if (ret < 0) break;
    if (size + (size_t)h->packet->size > capacity) {
      av_packet_unref(h->packet);
      return -2;
    }
    memcpy(out + size, h->packet->data, (size_t)h->packet->size);
    size += (size_t)h->packet->size;
    *is_key |= (h->packet->flags & AV_PKT_FLAG_KEY) != 0;
    av_packet_unref(h->packet);
  }
  if (ret != AVERROR(EAGAIN)) return -1;
  return (long)size;
}

/* Encodes one I420 frame into `out`. Returns the encoded size, 0 when the
 * encoder gave no frame, or a negative number on failure. `pts` and
 * `duration` are unused: frames are timed by the frame rate. Nothing refers
 * to the planes once it returns a frame or 0. */
long backcord_hwenc_encode(struct backcord_hwenc *h, const unsigned char *y, int y_stride,
                          const unsigned char *u, int u_stride, const unsigned char *v,
                          int v_stride, long long pts, unsigned long duration, int keyframe,
                          unsigned char *out, size_t capacity, int *is_key) {
  (void)pts;
  (void)duration;
  if (h->failed) return -1;
  int ret = h->lends ? lend(h, y, y_stride, u, u_stride, v, v_stride)
                     : fill(h, y, y_stride, u, u_stride, v, v_stride);
  if (ret < 0) return -1;
  long size = encode_frame(h, keyframe, out, capacity, is_key);
  if (h->lends) {
    av_frame_unref(h->frame);
    /* FFmpeg kept the frame for later, as after an error or with no free
     * surface: the planes may be gone by then, so nothing more is encoded
     * here. Closing only lets go of them. */
    if (h->lent) {
      h->failed = 1;
      return -1;
    }
  }
  return size;
}

/* Has NVENC's frames copied before they're handed over, as they were before
 * they were lent: for the test that both give the same stream. Returns 0. */
int backcord_hwenc_copies(struct backcord_hwenc *h) {
  if (!h->lends) return 0;
  h->lends = 0;
  return av_frame_get_buffer(h->frame, 0);
}

/* Changes the bitrate aimed for, from the next frame on, without a
 * keyframe: patches/ in vendor/ffmpeg-src make NVENC and VA-API follow it.
 * Returns 0. */
int backcord_hwenc_set_bitrate(struct backcord_hwenc *h, unsigned kbps) {
  set_rate(h->codec, kbps);
  return 0;
}

void backcord_hwenc_free(struct backcord_hwenc *h) {
  close_encoder(h);
  av_free(h);
}
