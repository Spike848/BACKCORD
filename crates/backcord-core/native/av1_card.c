/* Decoding AV1 on the graphics card, on Windows, for decode/gpu_av1.rs:
 * vendor/ffmpeg-src's FFmpeg reads the stream's headers and has the card's
 * video decoder make the pictures, through Direct3D 11 (D3D11VA), on the
 * device it's lent. FFmpeg has no AV1 decoder of its own for the processor:
 * what the card doesn't take is an error, on which dav1d goes on. Whole
 * temporal units in, as av1.c takes them, and textures out, valid until the
 * next picture or a flush. */
#include <errno.h>
#include <limits.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define COBJMACROS
#include <d3d11.h>

#include "libavcodec/avcodec.h"
#include "libavutil/hwcontext.h"
#include "libavutil/hwcontext_d3d11va.h"

/* The widest or tallest picture a stream may send, as in decode.c. */
enum { MAX_SIDE = 8192 };

/* decode.rs's CardPlanes numbers them so. */
enum { MATRIX_UNSAID = -1, MATRIX_601 = 0, MATRIX_709 = 1, MATRIX_2020 = 2 };

struct backcord_av1_card {
  AVCodecContext *context;
  AVPacket *packet;
  /* The picture given last, which FFmpeg draws no other over while it's held,
   * and where the next one comes. */
  AVFrame *frame;
  AVFrame *next;
};

/* gpu_av1.rs's RawPicture. */
struct backcord_av1_card_picture {
  ID3D11Texture2D *texture;
  unsigned index;
  int width;
  int height;
  int matrix;
  int full_range;
  int64_t time;
};

void backcord_av1_card_free(struct backcord_av1_card *decoder) {
  if (!decoder) return;
  av_frame_free(&decoder->frame);
  av_frame_free(&decoder->next);
  av_packet_free(&decoder->packet);
  avcodec_free_context(&decoder->context);
  free(decoder);
}

/* Direct3D 11's textures, or nothing: asked again without them, the card has
 * no decoder for the stream. */
static enum AVPixelFormat on_card(AVCodecContext *context, const enum AVPixelFormat *offered) {
  (void)context;
  for (; *offered != AV_PIX_FMT_NONE; offered++) {
    if (*offered == AV_PIX_FMT_D3D11) return AV_PIX_FMT_D3D11;
  }
  return AV_PIX_FMT_NONE;
}

/* What FFmpeg calls `device`, to which it holds a reference. */
static AVBufferRef *lend(ID3D11Device *device) {
  AVBufferRef *lent = av_hwdevice_ctx_alloc(AV_HWDEVICE_TYPE_D3D11VA);
  if (!lent) return NULL;
  AVD3D11VADeviceContext *into = ((AVHWDeviceContext *)lent->data)->hwctx;
  ID3D11Device_AddRef(device);
  into->device = device;
  if (av_hwdevice_ctx_init(lent) < 0) av_buffer_unref(&lent);
  return lent;
}

/* A decoder on `device`, whose calls any thread may make, or NULL. The
 * card's part opens with the first keyframe. */
struct backcord_av1_card *backcord_av1_card_new(ID3D11Device *device) {
  struct backcord_av1_card *decoder = calloc(1, sizeof *decoder);
  if (!decoder) return NULL;
  /* What fails is reported by its return value. */
  av_log_set_level(AV_LOG_QUIET);
  const AVCodec *av1 = avcodec_find_decoder(AV_CODEC_ID_AV1);
  decoder->context = av1 ? avcodec_alloc_context3(av1) : NULL;
  decoder->packet = av_packet_alloc();
  decoder->frame = av_frame_alloc();
  decoder->next = av_frame_alloc();
  if (!decoder->context || !decoder->packet || !decoder->frame || !decoder->next) goto failed;
  /* The context holds it from here on. */
  decoder->context->hw_device_ctx = lend(device);
  if (!decoder->context->hw_device_ctx) goto failed;
  decoder->context->get_format = on_card;
  decoder->context->thread_count = 1;
  decoder->context->max_pixels = (int64_t)MAX_SIDE * MAX_SIDE;
  if (avcodec_open2(decoder->context, av1, NULL) < 0) goto failed;
  return decoder;
failed:
  backcord_av1_card_free(decoder);
  return NULL;
}

/* Hands it a temporal unit showing at `time`, or with no data, the end: 0, or
 * -1 when it can't go on. */
int backcord_av1_card_send(struct backcord_av1_card *decoder, const unsigned char *data, size_t size,
                       int64_t time) {
  if (!data) {
    int sent = avcodec_send_packet(decoder->context, NULL);
    return sent < 0 && sent != AVERROR_EOF ? -1 : 0;
  }
  if (!size || size > INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE) return -1;
  /* With the zeros FFmpeg's readers may run on into. */
  if (av_new_packet(decoder->packet, (int)size) < 0) return -1;
  memcpy(decoder->packet->data, data, size);
  decoder->packet->pts = time;
  int sent = avcodec_send_packet(decoder->context, decoder->packet);
  av_packet_unref(decoder->packet);
  return sent < 0 ? -1 : 0;
}

/* Takes its next picture: 1 with one, 0 when it wants a unit or has ended, or
 * -1 when it failed. The card may still be drawing it: copying from the
 * texture waits for that. */
int backcord_av1_card_receive(struct backcord_av1_card *decoder,
                          struct backcord_av1_card_picture *picture) {
  AVFrame *frame = decoder->frame;
  int received = avcodec_receive_frame(decoder->context, decoder->next);
  if (received == AVERROR(EAGAIN) || received == AVERROR_EOF) return 0;
  if (received < 0) return -1;
  av_frame_unref(frame);
  av_frame_move_ref(frame, decoder->next);
  if (frame->format != AV_PIX_FMT_D3D11 || !frame->data[0]) return -1;
  int matrix = MATRIX_UNSAID;
  switch (frame->colorspace) {
    case AVCOL_SPC_BT709:
      matrix = MATRIX_709;
      break;
    case AVCOL_SPC_BT470BG:
    case AVCOL_SPC_SMPTE170M:
      matrix = MATRIX_601;
      break;
    case AVCOL_SPC_BT2020_NCL:
    case AVCOL_SPC_BT2020_CL:
      matrix = MATRIX_2020;
      break;
    default:
      break;
  }
  *picture = (struct backcord_av1_card_picture){
      .texture = (ID3D11Texture2D *)frame->data[0],
      .index = (unsigned)(intptr_t)frame->data[1],
      .width = frame->width,
      .height = frame->height,
      .matrix = matrix,
      .full_range = frame->color_range == AVCOL_RANGE_JPEG,
      .time = frame->pts,
  };
  return 1;
}

/* Forgets what it held, after the file moved. */
void backcord_av1_card_flush(struct backcord_av1_card *decoder) {
  av_frame_unref(decoder->frame);
  avcodec_flush_buffers(decoder->context);
}
