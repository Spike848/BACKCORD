/* Decoding H265 someone streams through Go Live, and a video file's, with
 * FFmpeg's HEVC decoder from vendor/ffmpeg-src: libwebrtc's FFmpeg, which
 * decode.c and video.c use for H264, has none. For a stream, the same
 * interface as decode.c: whole access units in, I420 planes out, valid
 * until the next call on the decoder. */
#include <limits.h>
#include <stdlib.h>
#include <string.h>

#include "libavcodec/avcodec.h"
#include "libavutil/pixdesc.h"

/* The widest or tallest picture a stream may send, as in decode.c. */
enum { MAX_SIDE = 8192 };

struct backcord_hevc {
  AVCodecContext *context;
  AVPacket *packet;
  AVFrame *frame;
  unsigned char *padded;
  size_t padded_size;
};

struct backcord_picture {
  int width;
  int height;
  const unsigned char *y;
  const unsigned char *u;
  const unsigned char *v;
  int y_stride;
  int u_stride;
  int v_stride;
};

void backcord_hevc_free(struct backcord_hevc *decoder) {
  if (!decoder) return;
  avcodec_free_context(&decoder->context);
  av_packet_free(&decoder->packet);
  av_frame_free(&decoder->frame);
  free(decoder->padded);
  free(decoder);
}

struct backcord_hevc *backcord_hevc_new(unsigned threads) {
  struct backcord_hevc *decoder = calloc(1, sizeof *decoder);
  if (!decoder) return NULL;
  av_log_set_level(AV_LOG_ERROR);
  const AVCodec *hevc = avcodec_find_decoder(AV_CODEC_ID_HEVC);
  decoder->context = hevc ? avcodec_alloc_context3(hevc) : NULL;
  decoder->packet = av_packet_alloc();
  decoder->frame = av_frame_alloc();
  if (!decoder->context || !decoder->packet || !decoder->frame) {
    backcord_hevc_free(decoder);
    return NULL;
  }
  decoder->context->thread_count = (int)threads;
  decoder->context->max_pixels = (int64_t)MAX_SIDE * MAX_SIDE;
  /* Show each frame as soon as it's decoded. */
  decoder->context->flags |= AV_CODEC_FLAG_LOW_DELAY;
  if (avcodec_open2(decoder->context, hevc, NULL) < 0) {
    backcord_hevc_free(decoder);
    return NULL;
  }
  return decoder;
}

/* Decodes one frame. Returns 1 with a picture, 0 when the decoder has none
 * yet, or a negative number when the frame couldn't be decoded. */
int backcord_hevc_decode(struct backcord_hevc *decoder, const unsigned char *data, size_t size,
                        struct backcord_picture *picture) {
  if (size > INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE) return -1;
  /* FFmpeg's bitstream readers may read a little past the end. */
  size_t needed = size + AV_INPUT_BUFFER_PADDING_SIZE;
  if (decoder->padded_size < needed) {
    unsigned char *grown = realloc(decoder->padded, needed);
    if (!grown) return -3;
    decoder->padded = grown;
    decoder->padded_size = needed;
  }
  memcpy(decoder->padded, data, size);
  memset(decoder->padded + size, 0, AV_INPUT_BUFFER_PADDING_SIZE);
  decoder->packet->data = decoder->padded;
  decoder->packet->size = (int)size;
  if (avcodec_send_packet(decoder->context, decoder->packet) < 0) return -1;
  av_frame_unref(decoder->frame);
  int received = avcodec_receive_frame(decoder->context, decoder->frame);
  if (received == AVERROR(EAGAIN)) return 0;
  if (received < 0) return -1;
  AVFrame *frame = decoder->frame;
  /* Main profile's 8-bit 4:2:0, as BACKCORD's encoders send; Main 10
   * pictures don't show. */
  if (frame->format != AV_PIX_FMT_YUV420P && frame->format != AV_PIX_FMT_YUVJ420P) return -2;
  if (frame->width > MAX_SIDE || frame->height > MAX_SIDE) return -2;
  picture->width = frame->width;
  picture->height = frame->height;
  picture->y = frame->data[0];
  picture->u = frame->data[1];
  picture->v = frame->data[2];
  picture->y_stride = frame->linesize[0];
  picture->u_stride = frame->linesize[1];
  picture->v_stride = frame->linesize[2];
  return 1;
}

/* A video file's HEVC pictures, for video.c, which reads the file with
 * libwebrtc's FFmpeg: only plain C types cross between the two FFmpegs. */
struct backcord_hevc_planes {
  int width;
  int height;
  int depth;
  /* How many times the colour planes are halved across and down. */
  int x_shift;
  int y_shift;
  const unsigned char *data[3];
  int stride[3];
  /* FFmpeg's numbers for its matrix and its brightness curve, which are the
   * standard's (H.273) in both FFmpegs. */
  int matrix;
  int transfer;
  int full_range;
  /* The packet's time it came from, in the stream's units. */
  int64_t pts;
};

/* A decoder for a file's pictures, with the stream's own configuration (an
 * MP4's hvcC, whose NAL units are length-prefixed), or NULL. Frames come in
 * the order they show, so B-frames are held back as the file needs. */
struct backcord_hevc *backcord_hevc_open(const unsigned char *extradata, int size,
                                         unsigned threads) {
  struct backcord_hevc *decoder = calloc(1, sizeof *decoder);
  if (!decoder) return NULL;
  av_log_set_level(AV_LOG_QUIET);
  const AVCodec *hevc = avcodec_find_decoder(AV_CODEC_ID_HEVC);
  decoder->context = hevc ? avcodec_alloc_context3(hevc) : NULL;
  decoder->packet = av_packet_alloc();
  decoder->frame = av_frame_alloc();
  if (!decoder->context || !decoder->packet || !decoder->frame) {
    backcord_hevc_free(decoder);
    return NULL;
  }
  if (extradata && size > 0) {
    decoder->context->extradata = av_mallocz((size_t)size + AV_INPUT_BUFFER_PADDING_SIZE);
    if (!decoder->context->extradata) {
      backcord_hevc_free(decoder);
      return NULL;
    }
    memcpy(decoder->context->extradata, extradata, (size_t)size);
    decoder->context->extradata_size = size;
  }
  decoder->context->thread_count = (int)threads;
  decoder->context->max_pixels = (int64_t)MAX_SIDE * MAX_SIDE;
  if (avcodec_open2(decoder->context, hevc, NULL) < 0) {
    backcord_hevc_free(decoder);
    return NULL;
  }
  return decoder;
}

/* Hands the decoder a file's packet with its time, or with no data, the
 * end of the file. A `hidden` packet's picture is only for others to build
 * on, and never comes. `extradata` is the configuration that starts with it,
 * in a file of joined clips, or NULL. 0, or -1 when the decoder can't go on;
 * a damaged packet is skipped. */
int backcord_hevc_send(struct backcord_hevc *decoder, const unsigned char *data, size_t size,
                       int64_t pts, int hidden, const unsigned char *extradata,
                       size_t extradata_size) {
  if (!data) {
    int sent = avcodec_send_packet(decoder->context, NULL);
    return sent < 0 && sent != AVERROR_EOF ? -1 : 0;
  }
  if (size > INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE) return -1;
  size_t needed = size + AV_INPUT_BUFFER_PADDING_SIZE;
  if (decoder->padded_size < needed) {
    unsigned char *grown = realloc(decoder->padded, needed);
    if (!grown) return -1;
    decoder->padded = grown;
    decoder->padded_size = needed;
  }
  memcpy(decoder->padded, data, size);
  memset(decoder->padded + size, 0, AV_INPUT_BUFFER_PADDING_SIZE);
  av_packet_unref(decoder->packet);
  decoder->packet->data = decoder->padded;
  decoder->packet->size = (int)size;
  decoder->packet->pts = pts;
  decoder->packet->flags = hidden ? AV_PKT_FLAG_DISCARD : 0;
  if (extradata && extradata_size > 0) {
    uint8_t *kept =
        av_packet_new_side_data(decoder->packet, AV_PKT_DATA_NEW_EXTRADATA, extradata_size);
    if (!kept) return -1;
    memcpy(kept, extradata, extradata_size);
  }
  int sent = avcodec_send_packet(decoder->context, decoder->packet);
  return sent < 0 && sent != AVERROR_INVALIDDATA ? -1 : 0;
}

/* Takes the decoder's next picture: 1 with one, valid until the next call,
 * 0 when it wants data or has ended, -1 when it failed, or -2 for a
 * picture that isn't three planes of YUV. */
int backcord_hevc_receive(struct backcord_hevc *decoder, struct backcord_hevc_planes *planes) {
  AVFrame *frame = decoder->frame;
  av_frame_unref(frame);
  int received = avcodec_receive_frame(decoder->context, frame);
  if (received == AVERROR(EAGAIN) || received == AVERROR_EOF) return 0;
  if (received < 0) return -1;
  const AVPixFmtDescriptor *format = av_pix_fmt_desc_get(frame->format);
  if (!format || format->nb_components != 3 || !(format->flags & AV_PIX_FMT_FLAG_PLANAR) ||
      (format->flags & (AV_PIX_FMT_FLAG_RGB | AV_PIX_FMT_FLAG_BE | AV_PIX_FMT_FLAG_FLOAT))) {
    return -2;
  }
  *planes = (struct backcord_hevc_planes){
      .width = frame->width,
      .height = frame->height,
      .depth = format->comp[0].depth,
      .x_shift = format->log2_chroma_w,
      .y_shift = format->log2_chroma_h,
      .matrix = frame->colorspace,
      .transfer = frame->color_trc,
      .full_range = frame->color_range == AVCOL_RANGE_JPEG,
      .pts = frame->best_effort_timestamp != AV_NOPTS_VALUE ? frame->best_effort_timestamp
                                                            : frame->pts,
  };
  for (int plane = 0; plane < 3; plane++) {
    planes->data[plane] = frame->data[plane];
    planes->stride[plane] = frame->linesize[plane];
  }
  return 1;
}

/* Forgets what the decoder held, after the file moved. */
void backcord_hevc_flush(struct backcord_hevc *decoder) {
  avcodec_flush_buffers(decoder->context);
}
