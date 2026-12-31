/* Video files: demuxed by FFmpeg's libavformat; pictures decoded by
 * libavcodec (H264), libvpx (VP8, VP9), dav1d (AV1) or, with BACKCORD_HEVC,
 * the HEVC decoder of vendor/ffmpeg-src (hevc.c), and scaled and
 * converted to RGBA by libyuv; sound decoded by libavcodec (AAC, Opus, MP3,
 * Vorbis, FLAC, PCM). All of it is inside BACKCORD's libwebrtc archive. The
 * caller supplies the file through two functions, so it can arrive while it
 * plays. Pictures show in 4:2:0, 4:2:2 or 4:4:4 at 8 or 10 bits, or in
 * 4:2:0 at 12, as far as libyuv goes. */
#include <limits.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "dav1d/dav1d.h"
#include "libavcodec/avcodec.h"
#include "libavformat/avformat.h"
#include "libavutil/display.h"
#include "libavutil/intreadwrite.h"
#include "libavutil/mem.h"
#include "libavutil/pixdesc.h"
#include "libyuv/convert_argb.h"
#include "libyuv/planar_functions.h"
#include "libyuv/rotate_argb.h"
#include "libyuv/scale.h"
#include "vpx/vp8dx.h"
#include "vpx/vpx_decoder.h"

enum { DECODER_AVCODEC, DECODER_VPX, DECODER_DAV1D, DECODER_HEVC, DECODER_CARD };

/* decode.rs's CardPlanes and CardFunctions: the graphics card's decoder,
 * which Rust drives. */
struct backcord_card_planes {
  int width;
  int height;
  /* The picture's own height, when the card gave it smaller. */
  int whole_height;
  int depth;
  const unsigned char *data[3];
  int stride[3];
  /* A MATRIX_ value, or -1 unsaid. */
  int matrix;
  int full_range;
  int64_t pts;
};
struct backcord_card_functions {
  int least_side;
  void *(*open)(int codec, const unsigned char *extradata, int size);
  int (*send)(void *card, const unsigned char *data, size_t size, int64_t pts, int64_t time,
              int keyframe, int hidden);
  int (*receive)(void *card, struct backcord_card_planes *planes);
  void (*shown)(void *card, int width, int height);
  int (*swap)(void *card, void *bytes);
  void (*flush)(void *card);
  void (*free)(void *card);
};

#ifdef BACKCORD_HEVC
/* hevc.c's, built against the other FFmpeg: only plain C types cross. */
struct backcord_hevc;
struct backcord_hevc_planes {
  int width;
  int height;
  int depth;
  int x_shift;
  int y_shift;
  const unsigned char *data[3];
  int stride[3];
  int matrix;
  int transfer;
  int full_range;
  int64_t pts;
};
struct backcord_hevc *backcord_hevc_open(const unsigned char *extradata, int size,
                                         unsigned threads);
int backcord_hevc_send(struct backcord_hevc *decoder, const unsigned char *data, size_t size,
                       int64_t pts, int hidden, const unsigned char *extradata,
                       size_t extradata_size);
int backcord_hevc_receive(struct backcord_hevc *decoder, struct backcord_hevc_planes *planes);
void backcord_hevc_flush(struct backcord_hevc *decoder);
void backcord_hevc_free(struct backcord_hevc *decoder);
#endif

/* The widest or tallest picture BACKCORD decodes. A file can claim any size,
 * and each picture would take that much memory. */
enum { MAX_SIDE = 8192 };

/* The most FFmpeg takes in one piece, for this whole process: a file of a few
 * bytes can claim tables of gigabytes. A plane of the largest picture at 16
 * bits is a quarter of it. */
#define MOST_AT_ONCE ((size_t)512 << 20)
/* The most a VP9 decoder's pictures take together: it keeps ten or so. */
#define MOST_VP9_BYTES ((size_t)2 << 30)
/* The pictures a VP9 decoder may hold: as many as libvpx's own list. */
enum { VP9_PICTURES = 16 };

/* What `m.offset` says of an AV1 packet whose picture stays hidden; dav1d
 * hands it on to the picture, and leaves it -1 for the others. */
enum { DAV1D_HIDDEN = 1 };
/* The most hidden pictures and damaged frames passed over before the next
 * packet: past any dav1d holds back. */
enum { DAV1D_TURNS = 64 };

/* The memory a VP9 decoder's pictures are in, kept and used again as libvpx
 * would its own, so a file can't claim more than MOST_VP9_BYTES. libvpx asks
 * for all of it here, whichever kind of frame changes the size. */
struct vp9_pictures {
  struct {
    uint8_t *data;
    size_t size;
    int used;
  } picture[VP9_PICTURES];
  size_t bytes;
};

/* The sample rates BACKCORD plays, past any real file's both ways. A file can
 * claim any: the resampler's table grows with a high one, and what it makes
 * of a packet with a low one, by gigabytes for a FLAC frame at 1 Hz. */
enum { MIN_SAMPLE_RATE = 1000, MAX_SAMPLE_RATE = 768000 };

/* What backcord_video_next returns. CARD_FAILED is the graphics card's alone,
 * on which the processor goes on (backcord_video_use_processor). */
enum {
  END = 0,
  PICTURE = 1,
  SOUND = 2,
  HELD = 3,
  FAILED = -1,
  UNSUPPORTED = -2,
  CARD_FAILED = -3
};

/* The most pictures' packets, and bytes of them, held back while reading on
 * to the sound: in a file, sound can trail its pictures by a second or so. */
enum { HELD_PACKETS = 256, HELD_BYTES = 4 << 20 };

/* Reads up to `size` bytes: how many, 0 at the end of the file, or a
 * negative number to give up. */
typedef int (*backcord_read)(void *source, uint8_t *buffer, int size);
/* Moves to `offset` as fseek does, returning the new position; with
 * AVSEEK_SIZE, returns the file's size. -1 when it can't. */
typedef int64_t (*backcord_seek)(void *source, int64_t offset, int whence);

struct backcord_video_info {
  int width;
  int height;
  /* -1 when the file doesn't say. */
  int64_t duration_ms;
  /* Both 0 without sound. */
  int sample_rate;
  int channels;
  /* Why it didn't open, a PROBLEM_ value, and its pictures' codec as FFmpeg
   * names it, once the file says. */
  int problem;
  char codec[32];
};

/* Why backcord_video_open gave NULL: the file can't be read, no decoder
 * here takes its pictures, they're larger than BACKCORD decodes, or the
 * decoder wouldn't start. */
enum {
  PROBLEM_NONE = 0,
  PROBLEM_DAMAGED = 1,
  PROBLEM_NO_DECODER = 2,
  PROBLEM_UNSUPPORTED = 3,
  PROBLEM_DECODER_FAILED = 4
};

/* How far a picture's colour planes are halved: across and down, across
 * only, or not at all. */
enum { LAYOUT_420, LAYOUT_422, LAYOUT_444 };

/* The matrix a picture's YUV was made with; BT.2020's is HDR phones'. */
enum { MATRIX_601 = 0, MATRIX_709 = 1, MATRIX_2020 = 2 };

/* What an HDR picture's brightness becomes on an ordinary screen: tables
 * for its curve, `transfer`. White, 203 nits, is 1. */
struct tone {
  int transfer;
  /* A colour's light by its 8-bit value. */
  float linear[256];
  /* HLG: how much brighter a screen shows a picture this bright. */
  float gain[1025];
  /* sRGB's 8-bit value for a light from 0 to 1. */
  uint8_t shown[4097];
};

/* A decoded picture as planes of Y, U and V, and how to read its colours.
 * Deeper than 8 bits, a sample takes two bytes. */
struct planes {
  int width;
  int height;
  int depth;
  /* A LAYOUT_ value, or -1 for one BACKCORD doesn't show. */
  int layout;
  const uint8_t *data[3];
  int stride[3];
  int matrix;
  /* AVCOL_TRC_SMPTE2084 (PQ) or AVCOL_TRC_ARIB_STD_B67 (HLG) for HDR, or 0. */
  int transfer;
  int full_range;
  /* How see-through it is, when it says: an 8-bit plane of its own size. */
  const uint8_t *alpha;
  int alpha_stride;
};

struct backcord_video {
  void *source;
  backcord_read read;
  backcord_seek seek;
  AVIOContext *io;
  AVFormatContext *format;
  AVPacket *packet;
  /* Where times start, in AV_TIME_BASE units. */
  int64_t start;
  int stream;
  int decoder;
  AVCodecContext *context;
  AVFrame *frame;
  vpx_codec_ctx_t vpx;
  int vpx_ready;
  vpx_codec_iter_t vpx_iter;
  int64_t vpx_pts;
  /* The packet's picture is only for others to build on. */
  int vpx_hidden;
  /* A WebM's transparency is a second video, packet by packet alongside the
   * first, whose brightness is the picture's alpha. */
  vpx_codec_iface_t *vpx_codec;
  vpx_codec_ctx_t vpx_alpha;
  struct vp9_pictures vp9_pictures;
  struct vp9_pictures vp9_alpha_pictures;
  int vpx_alpha_ready;
  vpx_codec_iter_t vpx_alpha_iter;
  int vpx_alpha_fresh;
  Dav1dContext *dav1d;
  Dav1dData dav1d_pending;
  Dav1dPicture dav1d_picture;
  int dav1d_holds;
  /* A packet was damaged, and a picture came, since the file opened. */
  int dav1d_damaged;
  int dav1d_shown;
#ifdef BACKCORD_HEVC
  struct backcord_hevc *hevc;
#endif
  /* The graphics card's decoder, while it's the one, and its functions,
   * while it may be. */
  const struct backcord_card_functions *cards;
  void *card;
  /* The threads the file was opened with, for a decoder in the card's place. */
  unsigned threads;
  /* How far its pictures turn clockwise to stand upright: 0, 90, 180 or 270.
   * A phone films on its side and says so. */
  int turn;
  /* The picture before it turns. */
  uint8_t *unturned;
  size_t unturned_size;
  /* Made at the first HDR picture. */
  struct tone *tone;
  /* The picture backcord_video_next gave last. */
  struct planes planes;
  int sound_stream;
  AVCodecContext *sound_context;
  /* The rate and channels of the samples below; a decoder may change them
   * from frame to frame, whatever the file said at the start. */
  int sample_rate;
  int channels;
  AVFrame *sound_frame;
  /* The sound backcord_video_next gave last, as interleaved floats. */
  float *samples;
  size_t samples_size;
  int sample_frames;
  /* Pictures' packets read ahead of the sound, oldest at `held_first`. */
  AVPacket *held[HELD_PACKETS];
  int held_first;
  int held_count;
  size_t held_bytes;
  /* The demuxer reached the end, and the sound's decoder was told. */
  int read_all;
  /* The picture decoder was told too. */
  int sent_all;
  /* Planes scaled to the size asked for. */
  uint8_t *scaled;
  size_t scaled_size;
  /* The alpha plane scaled to the size asked for. */
  uint8_t *scaled_alpha;
  size_t scaled_alpha_size;
};

static int read_packet(void *opaque, uint8_t *buffer, int size) {
  struct backcord_video *video = opaque;
  int got = video->read(video->source, buffer, size);
  if (got == 0) return AVERROR_EOF;
  return got < 0 ? AVERROR_EXIT : got;
}

static int64_t seek(void *opaque, int64_t offset, int whence) {
  struct backcord_video *video = opaque;
  return video->seek(video->source, offset, whence & ~AVSEEK_FORCE);
}

/* Lets go of the pictures' packets held back. */
static void drop_held(struct backcord_video *video) {
  for (int index = 0; index < video->held_count; index++) {
    av_packet_free(&video->held[(video->held_first + index) % HELD_PACKETS]);
  }
  video->held_first = 0;
  video->held_count = 0;
  video->held_bytes = 0;
}

/* Lends a VP9 decoder memory for a picture: 0, or -1 when it's too much. */
static int lend_vp9(void *kept, size_t least, vpx_codec_frame_buffer_t *lent) {
  struct vp9_pictures *pictures = kept;
  for (int index = 0; index < VP9_PICTURES; index++) {
    if (pictures->picture[index].used) continue;
    if (pictures->picture[index].size < least) {
      size_t others = pictures->bytes - pictures->picture[index].size;
      if (least > MOST_VP9_BYTES - others) return -1;
      free(pictures->picture[index].data);
      pictures->bytes = others;
      pictures->picture[index].size = 0;
      /* Clear, as libvpx asks: a damaged frame may show what it never wrote. */
      pictures->picture[index].data = calloc(1, least);
      if (!pictures->picture[index].data) return -1;
      pictures->picture[index].size = least;
      pictures->bytes += least;
    }
    pictures->picture[index].used = 1;
    lent->data = pictures->picture[index].data;
    lent->size = pictures->picture[index].size;
    lent->priv = &pictures->picture[index].used;
    return 0;
  }
  return -1;
}

/* A VP9 decoder is done with a picture's memory. */
static int return_vp9(void *kept, vpx_codec_frame_buffer_t *lent) {
  (void)kept;
  if (lent->priv) *(int *)lent->priv = 0;
  lent->priv = NULL;
  return 0;
}

/* After its decoder is gone. */
static void free_vp9(struct vp9_pictures *pictures) {
  for (int index = 0; index < VP9_PICTURES; index++) free(pictures->picture[index].data);
}

/* Starts a VP8 or VP9 decoder whose pictures `pictures` holds: libvpx takes
 * them for VP9 alone. */
static int open_vpx(vpx_codec_ctx_t *decoder, vpx_codec_iface_t *codec, unsigned threads,
                    struct vp9_pictures *pictures) {
  vpx_codec_dec_cfg_t config = {.threads = threads};
  if (vpx_codec_dec_init(decoder, codec, &config, 0)) return FAILED;
  if (codec == vpx_codec_vp9_dx() &&
      vpx_codec_set_frame_buffer_functions(decoder, lend_vp9, return_vp9, pictures)) {
    vpx_codec_destroy(decoder);
    return FAILED;
  }
  return 0;
}

/* Whether a VP8 or VP9 packet's keyframe says it's larger than BACKCORD decodes,
 * whatever the file said: libvpx allocates for it before a picture comes back
 * to check. */
static int vpx_too_large(vpx_codec_iface_t *codec, const uint8_t *data, size_t size) {
  vpx_codec_stream_info_t info = {.sz = sizeof info};
  if (size == 0 || size > UINT_MAX) return size != 0;
  /* What it can't read is left to the decoder, which refuses it too. */
  vpx_codec_peek_stream_info(codec, data, (unsigned)size, &info);
  return info.w > MAX_SIDE || info.h > MAX_SIDE;
}

void backcord_video_free(struct backcord_video *video) {
  if (!video) return;
  drop_held(video);
  avformat_close_input(&video->format);
  if (video->io) av_freep(&video->io->buffer);
  avio_context_free(&video->io);
  av_packet_free(&video->packet);
  avcodec_free_context(&video->context);
  av_frame_free(&video->frame);
  if (video->vpx_ready) vpx_codec_destroy(&video->vpx);
  if (video->vpx_alpha_ready) vpx_codec_destroy(&video->vpx_alpha);
  free_vp9(&video->vp9_pictures);
  free_vp9(&video->vp9_alpha_pictures);
  if (video->dav1d) {
    if (video->dav1d_holds) dav1d_picture_unref(&video->dav1d_picture);
    dav1d_data_unref(&video->dav1d_pending);
    dav1d_close(&video->dav1d);
  }
#ifdef BACKCORD_HEVC
  backcord_hevc_free(video->hevc);
#endif
  if (video->card) video->cards->free(video->card);
  avcodec_free_context(&video->sound_context);
  av_frame_free(&video->sound_frame);
  free(video->samples);
  free(video->scaled);
  free(video->scaled_alpha);
  free(video->unturned);
  free(video->tone);
  free(video);
}

static int open_decoder(struct backcord_video *video, const AVCodecParameters *parameters,
                        unsigned threads) {
  /* Four keep up with 1080p; more would only hold more pictures in memory. */
  if (threads > 4 && (int64_t)parameters->width * parameters->height <= 1920 * 1088) threads = 4;
  /* As CardFunctions' `open` numbers them. */
  int on_card = parameters->codec_id == AV_CODEC_ID_H264   ? 0
                : parameters->codec_id == AV_CODEC_ID_HEVC ? 1
                : parameters->codec_id == AV_CODEC_ID_AV1  ? 2
                                                           : -1;
  if (video->cards && on_card >= 0 &&
      FFMAX(parameters->width, parameters->height) >= video->cards->least_side) {
    video->card = video->cards->open(on_card, parameters->extradata, parameters->extradata_size);
    if (video->card) {
      video->decoder = DECODER_CARD;
      return 0;
    }
  }
  switch (parameters->codec_id) {
    case AV_CODEC_ID_H264: {
      const AVCodec *codec = avcodec_find_decoder(parameters->codec_id);
      video->decoder = DECODER_AVCODEC;
      video->context = codec ? avcodec_alloc_context3(codec) : NULL;
      video->frame = av_frame_alloc();
      if (!video->context || !video->frame) return FAILED;
      if (avcodec_parameters_to_context(video->context, parameters) < 0) return FAILED;
      video->context->thread_count = (int)threads;
      video->context->max_pixels = (int64_t)MAX_SIDE * MAX_SIDE;
      return avcodec_open2(video->context, codec, NULL) < 0 ? FAILED : 0;
    }
    case AV_CODEC_ID_VP8:
    case AV_CODEC_ID_VP9: {
      vpx_codec_iface_t *codec =
          parameters->codec_id == AV_CODEC_ID_VP8 ? vpx_codec_vp8_dx() : vpx_codec_vp9_dx();
      video->decoder = DECODER_VPX;
      video->vpx_codec = codec;
      if (open_vpx(&video->vpx, codec, threads, &video->vp9_pictures)) return FAILED;
      video->vpx_ready = 1;
      return 0;
    }
    case AV_CODEC_ID_AV1: {
      Dav1dSettings settings;
      dav1d_default_settings(&settings);
      /* The threads share one picture's tiles, four at most in most files:
       * past three at 1080p and four at 4K, they only wake each other. */
      int64_t pixels = (int64_t)parameters->width * parameters->height;
      unsigned useful = pixels <= 1920 * 1088 ? 3 : pixels <= 4096 * 2176 ? 4 : threads;
      settings.n_threads = (int)(threads < useful ? threads : useful);
      /* One picture at a time: with two at once, a damaged file had dav1d
       * wait for ever for a picture nobody decoded. */
      settings.max_frame_delay = 1;
      /* Damaged packets return errors; dav1d needn't print them too. */
      settings.logger.callback = NULL;
      settings.frame_size_limit = (unsigned)MAX_SIDE * MAX_SIDE;
      video->decoder = DECODER_DAV1D;
      return dav1d_open(&video->dav1d, &settings) < 0 ? FAILED : 0;
    }
#ifdef BACKCORD_HEVC
    case AV_CODEC_ID_HEVC:
      video->decoder = DECODER_HEVC;
      video->hevc =
          backcord_hevc_open(parameters->extradata, parameters->extradata_size, threads);
      return video->hevc ? 0 : FAILED;
#endif
    default:
      return UNSUPPORTED;
  }
}

/* Opens the sound, when the file has some BACKCORD can decode; without it, the
 * video plays silently. */
static void open_sound(struct backcord_video *video) {
  int stream = av_find_best_stream(video->format, AVMEDIA_TYPE_AUDIO, -1, video->stream, NULL, 0);
  if (stream < 0) return;
  const AVCodecParameters *parameters = video->format->streams[stream]->codecpar;
  const AVCodec *codec = avcodec_find_decoder(parameters->codec_id);
  AVCodecContext *context = codec ? avcodec_alloc_context3(codec) : NULL;
  AVFrame *frame = av_frame_alloc();
  if (!context || !frame || avcodec_parameters_to_context(context, parameters) < 0 ||
      avcodec_open2(context, codec, NULL) < 0 || context->sample_rate < MIN_SAMPLE_RATE ||
      context->sample_rate > MAX_SAMPLE_RATE || context->ch_layout.nb_channels <= 0) {
    avcodec_free_context(&context);
    av_frame_free(&frame);
    return;
  }
  video->sound_stream = stream;
  video->sound_context = context;
  video->sound_frame = frame;
  video->sample_rate = context->sample_rate;
  video->channels = context->ch_layout.nb_channels;
}

/* How far the stream's pictures turn clockwise to stand upright, in quarters.
 * A mirrored picture is only turned. */
static int turn_of(const AVCodecParameters *parameters) {
  const AVPacketSideData *said =
      av_packet_side_data_get(parameters->coded_side_data, parameters->nb_coded_side_data,
                              AV_PKT_DATA_DISPLAYMATRIX);
  if (!said || said->size < 9 * sizeof(int32_t)) return 0;
  double turn = -av_display_rotation_get((const int32_t *)said->data);
  if (isnan(turn)) return 0;
  int quarters = (int)lround(turn / 90);
  return (quarters % 4 + 4) % 4 * 90;
}

/* What backcord_video_open's `sound` asks for: the video alone, its sound
 * too, or only the sound of a file that may have no pictures, such as an MP3
 * or an Ogg file. */
enum { PICTURES_ONLY = 0, WITH_SOUND = 1, SOUND_ONLY = 2 };

/* Opens the first video in the file `source`, or returns NULL. With
 * `sound`, its sound comes too, or with SOUND_ONLY, only its sound, which
 * backcord_video_next gives without pictures. What it is goes in `info`.
 * With `cards`, the graphics card decodes the pictures it takes; when it
 * fails, backcord_video_use_processor puts the processor in its place. */
struct backcord_video *backcord_video_open(void *source, backcord_read read, backcord_seek seek_to,
                                   unsigned threads, int sound, struct backcord_video_info *info,
                                   const struct backcord_card_functions *cards) {
  /* FFmpeg writes to the standard error; BACKCORD reports what fails itself. */
  av_log_set_level(AV_LOG_QUIET);
  av_max_alloc(MOST_AT_ONCE);
  struct backcord_video *video = calloc(1, sizeof *video);
  if (!video) return NULL;
  video->source = source;
  video->read = read;
  video->seek = seek_to;
  video->sound_stream = -1;
  video->cards = cards;
  video->threads = threads;
  const int buffer_size = 1 << 16;
  unsigned char *buffer = av_malloc(buffer_size);
  video->io =
      buffer ? avio_alloc_context(buffer, buffer_size, 0, video, read_packet, NULL, seek) : NULL;
  video->format = avformat_alloc_context();
  video->packet = av_packet_alloc();
  if (!video->io) av_free(buffer);
  if (!video->io || !video->format || !video->packet) {
    backcord_video_free(video);
    return NULL;
  }
  video->format->pb = video->io;
  video->format->flags |= AVFMT_FLAG_CUSTOM_IO;
  /* Only the containers attachments, GIFs and voice messages come in: a file
   * that claims another is never read by a less-travelled demuxer. */
  video->format->format_whitelist =
      av_strdup("mov,mp4,m4a,3gp,matroska,webm,ogg,mp3,wav,flac,aac");
  /* It frees the context when it fails. */
  if (avformat_open_input(&video->format, NULL, NULL, NULL) < 0) {
    info->problem = PROBLEM_DAMAGED;
    video->format = NULL;
    backcord_video_free(video);
    return NULL;
  }
  if (sound == SOUND_ONLY) {
    video->stream = -1;
    /* An MP3's rate and channels are in its frames, not in a header. */
    if (avformat_find_stream_info(video->format, NULL) < 0) {
      backcord_video_free(video);
      return NULL;
    }
    open_sound(video);
    if (video->sound_stream < 0) {
      backcord_video_free(video);
      return NULL;
    }
    for (unsigned index = 0; index < video->format->nb_streams; index++) {
      if ((int)index != video->sound_stream) video->format->streams[index]->discard = AVDISCARD_ALL;
    }
    video->start = video->format->start_time == AV_NOPTS_VALUE ? 0 : video->format->start_time;
    info->duration_ms = video->format->duration != AV_NOPTS_VALUE
                            ? video->format->duration / (AV_TIME_BASE / 1000)
                            : -1;
    info->sample_rate = video->sample_rate;
    info->channels = video->channels;
    return video;
  }
  video->stream = av_find_best_stream(video->format, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
  if (video->stream < 0) {
    info->problem = PROBLEM_DAMAGED;
    backcord_video_free(video);
    return NULL;
  }
  const AVStream *stream = video->format->streams[video->stream];
  const AVCodecParameters *parameters = stream->codecpar;
  snprintf(info->codec, sizeof info->codec, "%s", avcodec_get_name(parameters->codec_id));
  if (parameters->width <= 0 || parameters->height <= 0 || parameters->width > MAX_SIDE ||
      parameters->height > MAX_SIDE) {
    info->problem = PROBLEM_UNSUPPORTED;
    backcord_video_free(video);
    return NULL;
  }
  int opened = open_decoder(video, parameters, threads);
  if (opened < 0) {
    info->problem = opened == UNSUPPORTED ? PROBLEM_NO_DECODER : PROBLEM_DECODER_FAILED;
    backcord_video_free(video);
    return NULL;
  }
  if (sound) open_sound(video);
  for (unsigned index = 0; index < video->format->nb_streams; index++) {
    if ((int)index != video->stream && (int)index != video->sound_stream) {
      video->format->streams[index]->discard = AVDISCARD_ALL;
    }
  }
  video->start = video->format->start_time == AV_NOPTS_VALUE ? 0 : video->format->start_time;
  video->turn = turn_of(parameters);
  int on_side = video->turn == 90 || video->turn == 270;
  info->width = on_side ? parameters->height : parameters->width;
  info->height = on_side ? parameters->width : parameters->height;
  if (video->format->duration != AV_NOPTS_VALUE) {
    info->duration_ms = video->format->duration / (AV_TIME_BASE / 1000);
  } else if (stream->duration != AV_NOPTS_VALUE) {
    info->duration_ms = av_rescale_q(stream->duration, stream->time_base, (AVRational){1, 1000});
  } else {
    info->duration_ms = -1;
  }
  info->sample_rate = video->sample_rate;
  info->channels = video->channels;
  return video;
}

/* The matrix of a picture `height` tall whose decoder says `said`, as FFmpeg
 * numbers them. When it doesn't say, the file may; HD pictures are BT.709's
 * when neither does. */
static int matrix_of(const struct backcord_video *video, int said, int height) {
  if (said == AVCOL_SPC_UNSPECIFIED) {
    said = video->format->streams[video->stream]->codecpar->color_space;
  }
  switch (said) {
    case AVCOL_SPC_UNSPECIFIED: return height >= 720 ? MATRIX_709 : MATRIX_601;
    case AVCOL_SPC_BT709: return MATRIX_709;
    case AVCOL_SPC_BT2020_NCL:
    case AVCOL_SPC_BT2020_CL: return MATRIX_2020;
    default: return MATRIX_601;
  }
}

/* The HDR curve of a picture whose decoder says `said`, or else the file, or
 * 0 when it isn't HDR. */
static int transfer_of(const struct backcord_video *video, int said) {
  if (said == AVCOL_TRC_UNSPECIFIED) {
    said = video->format->streams[video->stream]->codecpar->color_trc;
  }
  return said == AVCOL_TRC_SMPTE2084 || said == AVCOL_TRC_ARIB_STD_B67 ? said : 0;
}

/* A time in `stream`'s units as milliseconds from the start, or -1. Sound
 * an encoder primed with starts a little before; it counts as the start. */
static int64_t milliseconds(const struct backcord_video *video, int stream, int64_t pts) {
  if (pts == AV_NOPTS_VALUE) return -1;
  int64_t time = av_rescale_q(pts, video->format->streams[stream]->time_base, AV_TIME_BASE_Q);
  return FFMAX(time - video->start, 0) / (AV_TIME_BASE / 1000);
}

/* The layout whose colour planes are halved `x_shift` times across and
 * `y_shift` times down, or -1. */
static int layout(unsigned x_shift, unsigned y_shift) {
  if (x_shift == 0) return y_shift == 0 ? LAYOUT_444 : -1;
  if (x_shift == 1) return y_shift == 1 ? LAYOUT_420 : y_shift == 0 ? LAYOUT_422 : -1;
  return -1;
}

/* Whether libyuv can draw the picture: it has no 12-bit 4:2:2 or 4:4:4. */
static int drawable(const struct planes *planes) {
  if (planes->layout < 0) return 0;
  return planes->depth == 8 || planes->depth == 10 ||
         (planes->depth == 12 && planes->layout == LAYOUT_420);
}

/* Takes the picture decoder's next picture: 1 with one, 0 when it wants data. */
static int receive_picture(struct backcord_video *video, int64_t *time_ms) {
  struct planes *planes = &video->planes;
  /* Until a new picture comes, there's none: the last may be freed. */
  *planes = (struct planes){0};
  switch (video->decoder) {
    case DECODER_AVCODEC: {
      AVFrame *frame = video->frame;
      av_frame_unref(frame);
      int received = avcodec_receive_frame(video->context, frame);
      if (received == AVERROR(EAGAIN) || received == AVERROR_EOF) return 0;
      if (received < 0) return FAILED;
      /* Three planes, in this machine's byte order. */
      const AVPixFmtDescriptor *format = av_pix_fmt_desc_get(frame->format);
      if (!format || format->nb_components != 3 || !(format->flags & AV_PIX_FMT_FLAG_PLANAR) ||
          (format->flags & (AV_PIX_FMT_FLAG_RGB | AV_PIX_FMT_FLAG_BE | AV_PIX_FMT_FLAG_FLOAT))) {
        return UNSUPPORTED;
      }
      int jpeg = frame->format == AV_PIX_FMT_YUVJ420P || frame->format == AV_PIX_FMT_YUVJ422P ||
                 frame->format == AV_PIX_FMT_YUVJ444P;
      *planes = (struct planes){
          .width = frame->width,
          .height = frame->height,
          .depth = format->comp[0].depth,
          .layout = layout(format->log2_chroma_w, format->log2_chroma_h),
          .matrix = matrix_of(video, frame->colorspace, frame->height),
          .transfer = transfer_of(video, frame->color_trc),
          .full_range = frame->color_range == AVCOL_RANGE_JPEG || jpeg,
      };
      for (int plane = 0; plane < 3; plane++) {
        planes->data[plane] = frame->data[plane];
        planes->stride[plane] = frame->linesize[plane];
      }
      *time_ms = milliseconds(video, video->stream, frame->best_effort_timestamp);
      return 1;
    }
    case DECODER_VPX: {
      vpx_image_t *image = vpx_codec_get_frame(&video->vpx, &video->vpx_iter);
      if (!image || video->vpx_hidden) return 0;
      *planes = (struct planes){
          .width = (int)image->d_w,
          .height = (int)image->d_h,
          .depth = image->fmt & VPX_IMG_FMT_HIGHBITDEPTH ? (int)image->bit_depth : 8,
          .layout = layout(image->x_chroma_shift, image->y_chroma_shift),
          .matrix = matrix_of(video,
                              image->cs == VPX_CS_UNKNOWN   ? AVCOL_SPC_UNSPECIFIED
                              : image->cs == VPX_CS_BT_709  ? AVCOL_SPC_BT709
                              : image->cs == VPX_CS_BT_2020 ? AVCOL_SPC_BT2020_NCL
                                                            : AVCOL_SPC_SMPTE170M,
                              (int)image->d_h),
          .transfer = transfer_of(video, AVCOL_TRC_UNSPECIFIED),
          .full_range = image->range == VPX_CR_FULL_RANGE,
      };
      for (int plane = 0; plane < 3; plane++) {
        planes->data[plane] = image->planes[plane];
        planes->stride[plane] = image->stride[plane];
      }
      if (video->vpx_alpha_fresh) {
        vpx_image_t *alpha = vpx_codec_get_frame(&video->vpx_alpha, &video->vpx_alpha_iter);
        if (alpha && alpha->d_w == image->d_w && alpha->d_h == image->d_h &&
            !(alpha->fmt & VPX_IMG_FMT_HIGHBITDEPTH)) {
          planes->alpha = alpha->planes[0];
          planes->alpha_stride = alpha->stride[0];
        }
      }
      *time_ms = milliseconds(video, video->stream, video->vpx_pts);
      return 1;
    }
#ifdef BACKCORD_HEVC
    case DECODER_HEVC: {
      struct backcord_hevc_planes hevc;
      int received = backcord_hevc_receive(video->hevc, &hevc);
      if (received == 0) return 0;
      if (received < 0) return received == -2 ? UNSUPPORTED : FAILED;
      *planes = (struct planes){
          .width = hevc.width,
          .height = hevc.height,
          .depth = hevc.depth,
          .layout = layout((unsigned)hevc.x_shift, (unsigned)hevc.y_shift),
          .matrix = matrix_of(video, hevc.matrix, hevc.height),
          .transfer = transfer_of(video, hevc.transfer),
          .full_range = hevc.full_range,
      };
      for (int plane = 0; plane < 3; plane++) {
        planes->data[plane] = hevc.data[plane];
        planes->stride[plane] = hevc.stride[plane];
      }
      *time_ms = milliseconds(video, video->stream, hevc.pts);
      return 1;
    }
#endif
    case DECODER_CARD: {
      if (!video->card) return FAILED;
      struct backcord_card_planes card;
      int received = video->cards->receive(video->card, &card);
      if (received <= 0) return received < 0 ? CARD_FAILED : 0;
      *planes = (struct planes){
          .width = card.width,
          .height = card.height,
          .depth = card.depth,
          .layout = LAYOUT_420,
          .matrix = matrix_of(video,
                              card.matrix == MATRIX_709    ? AVCOL_SPC_BT709
                              : card.matrix == MATRIX_2020 ? AVCOL_SPC_BT2020_NCL
                              : card.matrix == MATRIX_601  ? AVCOL_SPC_SMPTE170M
                                                           : AVCOL_SPC_UNSPECIFIED,
                              card.whole_height),
          .transfer = transfer_of(video, AVCOL_TRC_UNSPECIFIED),
          .full_range = card.full_range,
      };
      for (int plane = 0; plane < 3; plane++) {
        planes->data[plane] = card.data[plane];
        planes->stride[plane] = card.stride[plane];
      }
      *time_ms = milliseconds(video, video->stream, card.pts);
      return 1;
    }
    default: {
      Dav1dPicture *picture = &video->dav1d_picture;
      for (int turn = 0;; turn++) {
        if (video->dav1d_holds) {
          dav1d_picture_unref(picture);
          video->dav1d_holds = 0;
        }
        if (turn == DAV1D_TURNS) {
          dav1d_data_unref(&video->dav1d_pending);
          return 0;
        }
        if (video->dav1d_pending.sz > 0) {
          int sent = dav1d_send_data(video->dav1d, &video->dav1d_pending);
          if (sent < 0 && sent != DAV1D_ERR(EAGAIN)) {
            /* A damaged packet is skipped; dav1d leaves it to be let go of. */
            dav1d_data_unref(&video->dav1d_pending);
            if (sent != DAV1D_ERR(EINVAL)) return FAILED;
            video->dav1d_damaged = 1;
          }
        }
        int got = dav1d_get_picture(video->dav1d, picture);
        if (got == DAV1D_ERR(EAGAIN)) {
          /* A file with nothing but damage can't play, rather than ending. */
          return video->sent_all && video->dav1d_damaged && !video->dav1d_shown ? FAILED : 0;
        }
        if (got == DAV1D_ERR(EINVAL)) {
          video->dav1d_damaged = 1;
          continue;
        }
        if (got < 0) return FAILED;
        video->dav1d_holds = 1;
        if (picture->m.offset != DAV1D_HIDDEN) break;
      }
      video->dav1d_shown = 1;
      const Dav1dSequenceHeader *sequence = picture->seq_hdr;
      *planes = (struct planes){
          .width = picture->p.w,
          .height = picture->p.h,
          .depth = picture->p.bpc,
          .layout = picture->p.layout == DAV1D_PIXEL_LAYOUT_I420   ? LAYOUT_420
                    : picture->p.layout == DAV1D_PIXEL_LAYOUT_I422 ? LAYOUT_422
                    : picture->p.layout == DAV1D_PIXEL_LAYOUT_I444 ? LAYOUT_444
                                                                   : -1,
          /* dav1d numbers them as FFmpeg does, by the standard. */
          .matrix = matrix_of(video, (int)sequence->mtrx, picture->p.h),
          .transfer = transfer_of(video, (int)sequence->trc),
          .full_range = sequence->color_range,
      };
      planes->data[0] = picture->data[0];
      planes->data[1] = picture->data[1];
      planes->data[2] = picture->data[2];
      planes->stride[0] = (int)picture->stride[0];
      planes->stride[1] = (int)picture->stride[1];
      planes->stride[2] = (int)picture->stride[1];
      *time_ms = milliseconds(video, video->stream, picture->m.timestamp);
      return 1;
    }
  }
}

/* One sample of `frame`'s channel `channel` at `index`, as a float. */
static float sample(const AVFrame *frame, int planar, int channels, int channel, int index) {
  int at = planar ? index : index * channels + channel;
  const uint8_t *data = frame->extended_data[planar ? channel : 0];
  switch (av_get_packed_sample_fmt(frame->format)) {
    case AV_SAMPLE_FMT_U8:
      return (data[at] - 128) / 128.0f;
    case AV_SAMPLE_FMT_S16:
      return ((const int16_t *)data)[at] / 32768.0f;
    case AV_SAMPLE_FMT_S32:
      return (float)(((const int32_t *)data)[at] / 2147483648.0);
    case AV_SAMPLE_FMT_FLT:
      return ((const float *)data)[at];
    case AV_SAMPLE_FMT_DBL:
      return (float)((const double *)data)[at];
    default:
      return 0;
  }
}

/* Takes the sound decoder's next samples: 1 with some, 0 when it wants data. */
static int receive_sound(struct backcord_video *video, int64_t *time_ms) {
  if (!video->sound_context) return 0;
  AVFrame *frame = video->sound_frame;
  av_frame_unref(frame);
  int received = avcodec_receive_frame(video->sound_context, frame);
  if (received == AVERROR(EAGAIN) || received == AVERROR_EOF) return 0;
  /* Sound that can't be decoded is left out. */
  if (received < 0) return 0;
  int channels = frame->ch_layout.nb_channels;
  if (channels <= 0 || frame->nb_samples <= 0 || frame->sample_rate < MIN_SAMPLE_RATE ||
      frame->sample_rate > MAX_SAMPLE_RATE) {
    return 0;
  }
  size_t needed = (size_t)frame->nb_samples * (size_t)channels * sizeof(float);
  if (video->samples_size < needed) {
    float *grown = realloc(video->samples, needed);
    if (!grown) return FAILED;
    video->samples = grown;
    video->samples_size = needed;
  }
  int planar = av_sample_fmt_is_planar(frame->format);
  for (int index = 0; index < frame->nb_samples; index++) {
    for (int channel = 0; channel < channels; channel++) {
      video->samples[index * channels + channel] = sample(frame, planar, channels, channel, index);
    }
  }
  video->sample_frames = frame->nb_samples;
  video->sample_rate = frame->sample_rate;
  video->channels = channels;
  *time_ms = milliseconds(video, video->sound_stream, frame->best_effort_timestamp);
  return 1;
}

/* Reads the file's next packet into `packet`: 1 with the pictures', 0 after
 * handing the sound's to its decoder or at the end, or FAILED. */
static int demux(struct backcord_video *video, AVPacket *packet) {
  for (;;) {
    int read = av_read_frame(video->format, packet);
    if (read == AVERROR_EXIT) return FAILED;
    /* A damaged file shows what came before the damage. */
    if (read < 0) {
      video->read_all = 1;
      if (video->sound_context) avcodec_send_packet(video->sound_context, NULL);
      return 0;
    }
    if (packet->stream_index == video->stream) return 1;
    if (packet->stream_index == video->sound_stream) {
      /* Damaged sound is left out. */
      avcodec_send_packet(video->sound_context, packet);
      av_packet_unref(packet);
      return 0;
    }
    av_packet_unref(packet);
  }
}

/* Decodes a packet's transparency, when it has some. Without it, or if it
 * fails, the picture simply shows solid. */
static void feed_alpha(struct backcord_video *video, const AVPacket *packet) {
  /* The packet's BlockAdditional: an 8-byte id, 1 for alpha, then its video. */
  size_t size = 0;
  const uint8_t *data =
      av_packet_get_side_data(packet, AV_PKT_DATA_MATROSKA_BLOCKADDITIONAL, &size);
  video->vpx_alpha_fresh = 0;
  if (!data || size <= 8 || AV_RB64(data) != 1) return;
  if (vpx_too_large(video->vpx_codec, data + 8, size - 8)) return;
  if (!video->vpx_alpha_ready) {
    /* A picture's alpha takes little, and most videos have none. */
    if (open_vpx(&video->vpx_alpha, video->vpx_codec, 1, &video->vp9_alpha_pictures)) return;
    video->vpx_alpha_ready = 1;
  }
  video->vpx_alpha_iter = NULL;
  video->vpx_alpha_fresh =
      vpx_codec_decode(&video->vpx_alpha, data + 8, (unsigned)(size - 8), NULL, 0) == VPX_CODEC_OK;
}

/* Hands the picture decoder its next packet, held back or read from the
 * file, or tells it the file ended. */
static int feed(struct backcord_video *video) {
  /* dav1d refused data yet had no picture to give back. */
  if (video->decoder == DECODER_DAV1D && video->dav1d_pending.sz > 0) return FAILED;
  AVPacket *packet = video->packet;
  if (video->held_count > 0) {
    AVPacket **held = &video->held[video->held_first];
    video->held_bytes -= (size_t)(*held)->size;
    av_packet_move_ref(packet, *held);
    av_packet_free(held);
    video->held_first = (video->held_first + 1) % HELD_PACKETS;
    video->held_count--;
  } else if (video->read_all) {
    video->sent_all = 1;
    if (video->decoder == DECODER_AVCODEC) avcodec_send_packet(video->context, NULL);
#ifdef BACKCORD_HEVC
    if (video->decoder == DECODER_HEVC) backcord_hevc_send(video->hevc, NULL, 0, 0, 0, NULL, 0);
#endif
    if (video->decoder == DECODER_CARD &&
        video->card && video->cards->send(video->card, NULL, 0, 0, 0, 0, 0) < 0) {
      return CARD_FAILED;
    }
    return 0;
  } else {
    int read = demux(video, packet);
    if (read <= 0) return read;
  }
  int result = 0;
  switch (video->decoder) {
    case DECODER_AVCODEC: {
      int sent = avcodec_send_packet(video->context, packet);
      /* A damaged packet is skipped. */
      if (sent < 0 && sent != AVERROR_INVALIDDATA) result = FAILED;
      break;
    }
    case DECODER_VPX:
      if (vpx_too_large(video->vpx_codec, packet->data, (size_t)packet->size)) {
        result = FAILED;
        break;
      }
      video->vpx_iter = NULL;
      video->vpx_pts = packet->pts;
      video->vpx_hidden = (packet->flags & AV_PKT_FLAG_DISCARD) != 0;
      vpx_codec_decode(&video->vpx, packet->data, (unsigned)packet->size, NULL, 0);
      feed_alpha(video, packet);
      break;
#ifdef BACKCORD_HEVC
    case DECODER_HEVC: {
      /* Joined clips, each with parameters of its own. */
      size_t changed = 0;
      const uint8_t *extradata =
          av_packet_get_side_data(packet, AV_PKT_DATA_NEW_EXTRADATA, &changed);
      if (packet->size > 0 &&
          backcord_hevc_send(video->hevc, packet->data, (size_t)packet->size, packet->pts,
                             (packet->flags & AV_PKT_FLAG_DISCARD) != 0, extradata,
                             changed) < 0) {
        result = FAILED;
      }
      break;
    }
#endif
    case DECODER_CARD: {
      if (!video->card) {
        result = FAILED;
        break;
      }
      if (packet->size <= 0) break;
      /* Joined clips, each with parameters of its own: the card's decoder has
       * the first's alone, so the processor takes them. */
      size_t changed = 0;
      if (av_packet_get_side_data(packet, AV_PKT_DATA_NEW_EXTRADATA, &changed) && changed > 0) {
        result = CARD_FAILED;
        break;
      }
      int64_t pts = packet->pts != AV_NOPTS_VALUE ? packet->pts : packet->dts;
      /* The card knows a picture only by its time. */
      if (pts == AV_NOPTS_VALUE) {
        result = CARD_FAILED;
        break;
      }
      AVRational unit = {1, 10000000};
      int64_t time = av_rescale_q(pts, video->format->streams[video->stream]->time_base, unit);
      if (video->cards->send(video->card, packet->data, (size_t)packet->size, pts, time,
                             (packet->flags & AV_PKT_FLAG_KEY) != 0,
                             (packet->flags & AV_PKT_FLAG_DISCARD) != 0) < 0) {
        result = CARD_FAILED;
      }
      break;
    }
    default: {
      /* dav1d takes no empty data. */
      if (packet->size <= 0) break;
      uint8_t *data = dav1d_data_create(&video->dav1d_pending, (size_t)packet->size);
      if (!data) {
        result = FAILED;
        break;
      }
      memcpy(data, packet->data, (size_t)packet->size);
      video->dav1d_pending.m.timestamp = packet->pts;
      if (packet->flags & AV_PKT_FLAG_DISCARD) video->dav1d_pending.m.offset = DAV1D_HIDDEN;
      break;
    }
  }
  av_packet_unref(packet);
  return result;
}

/* Reads on towards the sound, holding back the pictures' packets: 0 after a
 * packet, HELD when no more can be held or the sound ended, or FAILED. */
static int feed_sound(struct backcord_video *video) {
  if (!video->sound_context || video->read_all || video->held_count == HELD_PACKETS ||
      video->held_bytes >= HELD_BYTES) {
    return HELD;
  }
  AVPacket *packet = video->packet;
  int read = demux(video, packet);
  if (read <= 0) return read;
  AVPacket *held = av_packet_alloc();
  if (!held) {
    av_packet_unref(packet);
    return FAILED;
  }
  av_packet_move_ref(held, packet);
  video->held[(video->held_first + video->held_count) % HELD_PACKETS] = held;
  video->held_count++;
  video->held_bytes += (size_t)held->size;
  return 0;
}

/* Decodes up to the next picture or sound, in the order the file has them,
 * with when it plays in milliseconds from the start, or -1 when the file
 * doesn't say. Returns PICTURE or SOUND, which stay until the next call; END;
 * or a negative number when the video can't play. Without `pictures`, only
 * sound comes, the pictures' packets held back for later calls, or HELD. */
int backcord_video_next(struct backcord_video *video, int64_t *time_ms, int pictures) {
  for (;;) {
    if (pictures) {
      int got = receive_picture(video, time_ms);
      if (got < 0) return got;
      if (got) {
        if (!drawable(&video->planes)) return UNSUPPORTED;
        if (video->planes.width <= 0 || video->planes.height <= 0 ||
            video->planes.width > MAX_SIDE || video->planes.height > MAX_SIDE) {
          return video->card ? CARD_FAILED : FAILED;
        }
        return PICTURE;
      }
    }
    int got = receive_sound(video, time_ms);
    if (got < 0) return got;
    if (got) return SOUND;
    if (!pictures) {
      int fed = feed_sound(video);
      if (fed != 0) return fed;
      continue;
    }
    if (video->sent_all) return END;
    int fed = feed(video);
    if (fed < 0) return fed;
  }
}

/* Orders two times, for qsort. */
static int earlier(const void *a, const void *b) {
  int64_t x = *(const int64_t *)a, y = *(const int64_t *)b;
  return (x > y) - (x < y);
}

/* Writes the times, in milliseconds from the start, of up to `most` of the
 * video's pictures into `times` in the order they show, read from its packets
 * without decoding them, and returns how many; FAILED when a packet has no
 * time. It reads to the end: the video decodes nothing after. */
int backcord_video_times(struct backcord_video *video, int64_t *times, int most) {
  int count = 0;
  AVPacket *packet = video->packet;
  while (count < most && av_read_frame(video->format, packet) >= 0) {
    if (packet->stream_index == video->stream && !(packet->flags & AV_PKT_FLAG_DISCARD)) {
      int64_t pts = packet->pts != AV_NOPTS_VALUE ? packet->pts : packet->dts;
      if (pts == AV_NOPTS_VALUE) {
        av_packet_unref(packet);
        return FAILED;
      }
      times[count++] = milliseconds(video, video->stream, pts);
    }
    av_packet_unref(packet);
  }
  qsort(times, (size_t)count, sizeof *times, earlier);
  return count;
}

typedef int (*scale_8)(const uint8_t *, int, const uint8_t *, int, const uint8_t *, int, int, int,
                       uint8_t *, int, uint8_t *, int, uint8_t *, int, int, int, enum FilterMode);
typedef int (*scale_16)(const uint16_t *, int, const uint16_t *, int, const uint16_t *, int, int,
                        int, uint16_t *, int, uint16_t *, int, uint16_t *, int, int, int,
                        enum FilterMode);
typedef int (*to_argb_8)(const uint8_t *, int, const uint8_t *, int, const uint8_t *, int,
                         uint8_t *, int, const struct YuvConstants *, int, int);
typedef int (*to_argb_16)(const uint16_t *, int, const uint16_t *, int, const uint16_t *, int,
                          uint8_t *, int, const struct YuvConstants *, int, int);

/* libyuv's functions for each layout. */
static const scale_8 SCALE_8[] = {I420Scale, I422Scale, I444Scale};
static const scale_16 SCALE_16[] = {I420Scale_16, I422Scale_16, I444Scale_16};
static const to_argb_8 TO_ARGB_8[] = {I420ToARGBMatrix, I422ToARGBMatrix, I444ToARGBMatrix};
static const to_argb_16 TO_ARGB_10[] = {I010ToARGBMatrix, I210ToARGBMatrix, I410ToARGBMatrix};

/* Puts the picture's alpha, when it has one, into `rgba`, `width` by `height`. */
static int apply_alpha(struct backcord_video *video, unsigned char *rgba, int width, int height) {
  const struct planes *planes = &video->planes;
  const uint8_t *alpha = planes->alpha;
  int stride = planes->alpha_stride;
  if (!alpha) return 0;
  if (width != planes->width || height != planes->height) {
    size_t size = (size_t)width * (size_t)height;
    if (video->scaled_alpha_size < size) {
      uint8_t *grown = realloc(video->scaled_alpha, size);
      if (!grown) return FAILED;
      video->scaled_alpha = grown;
      video->scaled_alpha_size = size;
    }
    ScalePlane(alpha, stride, planes->width, planes->height, video->scaled_alpha, width, width,
               height, kFilterBox);
    alpha = video->scaled_alpha;
    stride = width;
  }
  for (int row = 0; row < height; row++) {
    const uint8_t *from = alpha + (ptrdiff_t)row * stride;
    unsigned char *to = rgba + (ptrdiff_t)row * width * 4 + 3;
    for (int column = 0; column < width; column++) to[column * 4] = from[column];
  }
  return 0;
}

/* The brightest an HDR picture gets, 1000 nits, with white at 203. */
#define HDR_PEAK (1000.0 / 203.0)

/* The tables for `transfer`, made once; NULL without memory. */
static const struct tone *tone_of(struct backcord_video *video, int transfer) {
  if (video->tone && video->tone->transfer == transfer) return video->tone;
  if (!video->tone) video->tone = malloc(sizeof *video->tone);
  struct tone *tone = video->tone;
  if (!tone) return NULL;
  tone->transfer = transfer;
  for (int index = 0; index < 256; index++) {
    double value = index / 255.0;
    double light;
    if (transfer == AVCOL_TRC_SMPTE2084) {
      /* SMPTE ST 2084: nits by the screen, up to 10000. */
      double root = pow(value, 1 / 78.84375);
      double part = FFMAX(root - 0.8359375, 0) / (18.8515625 - 18.6875 * root);
      light = FFMIN(pow(part, 1 / 0.1593017578125) * 10000 / 203, HDR_PEAK);
    } else {
      /* ARIB STD-B67: the scene's light, from 0 to 1. */
      light = value <= 0.5 ? value * value / 3
                           : (exp((value - 0.55991073) / 0.17883277) + 0.28466892) / 12;
    }
    tone->linear[index] = (float)light;
  }
  /* HLG on a screen of 1000 nits, whose gamma is 1.2. */
  for (int index = 0; index <= 1024; index++) {
    tone->gain[index] = (float)(pow(index / 1024.0, 0.2) * HDR_PEAK);
  }
  for (int index = 0; index <= 4096; index++) {
    double light = index / 4096.0;
    double value = light <= 0.0031308 ? light * 12.92 : 1.055 * pow(light, 1 / 2.4) - 0.055;
    tone->shown[index] = (uint8_t)(value * 255 + 0.5);
  }
  return tone;
}

/* Turns an HDR picture's `count` pixels, BT.2020's colours along its curve,
 * into an ordinary screen's: light up to half of white stays as it is, and what's
 * brighter is pressed into the rest, every colour of a pixel alike. */
static void tone_map(const struct tone *tone, unsigned char *rgba, size_t count) {
  const float knee = 0.5f;
  const float most = ((float)HDR_PEAK - knee) / (1 - knee);
  const int hlg = tone->transfer == AVCOL_TRC_ARIB_STD_B67;
  for (unsigned char *end = rgba + count * 4; rgba < end; rgba += 4) {
    float r = tone->linear[rgba[0]], g = tone->linear[rgba[1]], b = tone->linear[rgba[2]];
    if (hlg) {
      float bright = 0.2627f * r + 0.678f * g + 0.0593f * b;
      float gain = tone->gain[FFMIN((int)(bright * 1024 + 0.5f), 1024)];
      r *= gain, g *= gain, b *= gain;
    }
    float red = FFMAX(1.6605f * r - 0.5876f * g - 0.0728f * b, 0.0f);
    float green = FFMAX(-0.1246f * r + 1.1329f * g - 0.0083f * b, 0.0f);
    float blue = FFMAX(-0.0182f * r - 0.1006f * g + 1.1187f * b, 0.0f);
    float peak = FFMAX(red, FFMAX(green, blue));
    float scale = 4096;
    if (peak > knee) {
      float over = (peak - knee) / (1 - knee);
      scale *= (knee + (1 - knee) * over / (1 + over) * (1 + most) / most) / peak;
    }
    rgba[0] = tone->shown[FFMIN((int)(red * scale + 0.5f), 4096)];
    rgba[1] = tone->shown[FFMIN((int)(green * scale + 0.5f), 4096)];
    rgba[2] = tone->shown[FFMIN((int)(blue * scale + 0.5f), 4096)];
  }
}

/* A picture's matrix and range as one number, for constants_of. */
static int colours_of(const struct planes *planes) {
  return planes->matrix * 2 + (planes->full_range ? 1 : 0);
}

/* libyuv's constants for R, G, B, A in memory: those with U and V swapped. */
static const struct YuvConstants *constants_of(int colours) {
  int full_range = colours & 1;
  switch (colours >> 1) {
    case MATRIX_709: return full_range ? &kYvuF709Constants : &kYvuH709Constants;
    case MATRIX_2020: return full_range ? &kYvuV2020Constants : &kYvu2020Constants;
    default: return full_range ? &kYvuJPEGConstants : &kYvuI601Constants;
  }
}

/* The picture as it was filmed, before it turns or its HDR is pressed, as
 * backcord_video_picture writes it. */
static int draw(struct backcord_video *video, unsigned char *rgba, int width, int height) {
  const struct planes *planes = &video->planes;
  const uint8_t *y = planes->data[0], *u = planes->data[1], *v = planes->data[2];
  int y_stride = planes->stride[0], u_stride = planes->stride[1], v_stride = planes->stride[2];
  if (!y) return FAILED;
  int layout = planes->layout;
  /* A sample's bytes. libyuv counts a deeper picture's strides in samples. */
  int bytes = planes->depth > 8 ? 2 : 1;
  if (width != planes->width || height != planes->height) {
    int chroma_width = layout == LAYOUT_444 ? width : (width + 1) / 2;
    int chroma_height = layout == LAYOUT_420 ? (height + 1) / 2 : height;
    size_t luma = (size_t)width * (size_t)height * (size_t)bytes;
    size_t chroma = (size_t)chroma_width * (size_t)chroma_height * (size_t)bytes;
    if (video->scaled_size < luma + 2 * chroma) {
      uint8_t *grown = realloc(video->scaled, luma + 2 * chroma);
      if (!grown) return FAILED;
      video->scaled = grown;
      video->scaled_size = luma + 2 * chroma;
    }
    uint8_t *scaled_y = video->scaled, *scaled_u = scaled_y + luma, *scaled_v = scaled_u + chroma;
    int failed =
        bytes == 1
            ? SCALE_8[layout](y, y_stride, u, u_stride, v, v_stride, planes->width, planes->height,
                              scaled_y, width, scaled_u, chroma_width, scaled_v, chroma_width,
                              width, height, kFilterBox)
            : SCALE_16[layout]((const uint16_t *)y, y_stride / 2, (const uint16_t *)u,
                               u_stride / 2, (const uint16_t *)v, v_stride / 2, planes->width,
                               planes->height, (uint16_t *)scaled_y, width, (uint16_t *)scaled_u,
                               chroma_width, (uint16_t *)scaled_v, chroma_width, width, height,
                               kFilterBox);
    if (failed) return FAILED;
    y = scaled_y, u = scaled_u, v = scaled_v;
    y_stride = width * bytes, u_stride = chroma_width * bytes, v_stride = chroma_width * bytes;
  }
  const struct YuvConstants *matrix = constants_of(colours_of(planes));
  /* libyuv's ABGR is R, G, B, A in memory: its ARGB with U and V swapped. */
  if (bytes == 1) {
    if (TO_ARGB_8[layout](y, y_stride, v, v_stride, u, u_stride, rgba, width * 4, matrix, width,
                          height)) {
      return FAILED;
    }
    return apply_alpha(video, rgba, width, height);
  }
  /* backcord_video_next gives 12-bit pictures only in 4:2:0. */
  to_argb_16 to_argb = planes->depth == 10 ? TO_ARGB_10[layout] : I012ToARGBMatrix;
  return to_argb((const uint16_t *)y, y_stride / 2, (const uint16_t *)v, v_stride / 2,
                 (const uint16_t *)u, u_stride / 2, rgba, width * 4, matrix, width, height)
             ? FAILED
             : 0;
}

/* Writes the picture backcord_video_next gave last into `rgba`, `width * 4`
 * bytes a row, upright, scaled to `width` by `height`. */
int backcord_video_picture(struct backcord_video *video, unsigned char *rgba, int width, int height) {
  int on_side = video->turn == 90 || video->turn == 270;
  int from_width = on_side ? height : width, from_height = on_side ? width : height;
  size_t pixels = (size_t)width * (size_t)height;
  unsigned char *into = rgba;
  if (video->turn) {
    if (video->unturned_size < pixels * 4) {
      uint8_t *grown = realloc(video->unturned, pixels * 4);
      if (!grown) return FAILED;
      video->unturned = grown;
      video->unturned_size = pixels * 4;
    }
    into = video->unturned;
  }
  if (draw(video, into, from_width, from_height) < 0) return FAILED;
  if (video->planes.transfer) {
    const struct tone *tone = tone_of(video, video->planes.transfer);
    if (!tone) return FAILED;
    tone_map(tone, into, pixels);
  }
  if (!video->turn) return 0;
  return ARGBRotate(into, from_width * 4, rgba, width * 4, from_width, from_height,
                    (enum RotationMode)video->turn)
             ? FAILED
             : 0;
}

/* The colours of the picture backcord_video_next gave last, when it's a plain
 * one: 8-bit 4:2:0, upright, with no HDR and no transparency, so its planes
 * and backcord_video_colour give what backcord_video_picture does. FAILED for
 * any other. */
int backcord_video_plain(const struct backcord_video *video) {
  const struct planes *planes = &video->planes;
  int plain = planes->data[0] && planes->depth == 8 && planes->layout == LAYOUT_420 &&
              !planes->alpha && !planes->transfer && !video->turn;
  return plain ? colours_of(planes) : FAILED;
}

/* Swaps the plain picture's planes, when the graphics card's decoder has them
 * at `width` by `height`, for `bytes`, a Rust Vec: 1 once done, after which
 * the picture is the caller's alone, or 0. */
int backcord_video_swap(struct backcord_video *video, void *bytes, int width, int height) {
  if (!video->card || video->planes.width != width || video->planes.height != height) return 0;
  if (!video->cards->swap(video->card, bytes)) return 0;
  video->planes = (struct planes){0};
  return 1;
}

/* Writes the plain picture's planes into `i420`, scaled to `width` by
 * `height`: Y, then U and V, each half as wide and as high, rounded up. */
int backcord_video_planes(struct backcord_video *video, uint8_t *i420, int width, int height) {
  const struct planes *planes = &video->planes;
  int chroma_width = (width + 1) / 2, chroma_height = (height + 1) / 2;
  uint8_t *u = i420 + (size_t)width * (size_t)height;
  uint8_t *v = u + (size_t)chroma_width * (size_t)chroma_height;
  if (width != planes->width || height != planes->height) {
    return I420Scale(planes->data[0], planes->stride[0], planes->data[1], planes->stride[1],
                     planes->data[2], planes->stride[2], planes->width, planes->height, i420, width,
                     u, chroma_width, v, chroma_width, width, height, kFilterBox)
               ? FAILED
               : 0;
  }
  CopyPlane(planes->data[0], planes->stride[0], i420, width, width, height);
  CopyPlane(planes->data[1], planes->stride[1], u, chroma_width, chroma_width, chroma_height);
  CopyPlane(planes->data[2], planes->stride[2], v, chroma_width, chroma_width, chroma_height);
  return 0;
}

/* Writes planes backcord_video_planes made, of a picture of `colours`
 * (backcord_video_plain), into `rgba`, `width * 4` bytes a row. */
int backcord_video_colour(const uint8_t *i420, int width, int height, int colours,
                      unsigned char *rgba) {
  int chroma_width = (width + 1) / 2, chroma_height = (height + 1) / 2;
  const uint8_t *u = i420 + (size_t)width * (size_t)height;
  const uint8_t *v = u + (size_t)chroma_width * (size_t)chroma_height;
  return I420ToARGBMatrix(i420, width, v, chroma_width, u, chroma_width, rgba, width * 4,
                          constants_of(colours), width, height)
             ? FAILED
             : 0;
}

/* Says the size pictures will be asked for at, so the graphics card can hand
 * them over smaller. They may still be asked for at any other. */
void backcord_video_shown_at(struct backcord_video *video, int width, int height) {
  if (!video->card) return;
  int on_side = video->turn == 90 || video->turn == 270;
  video->cards->shown(video->card, on_side ? height : width, on_side ? width : height);
}

/* The sound backcord_video_next gave last: frames of interleaved floats, one
 * a channel, and their rate and channels. */
const float *backcord_video_sound(const struct backcord_video *video, int *frames, int *rate,
                              int *channels) {
  *frames = video->sample_frames;
  *rate = video->sample_rate;
  *channels = video->channels;
  return video->samples;
}

/* Has the processor decode the pictures from here on, after the graphics
 * card's decoder failed: 1 once it does, 0 when the card wasn't decoding, or
 * FAILED. The caller then seeks to where it was. */
int backcord_video_use_processor(struct backcord_video *video) {
  if (!video->card) return 0;
  video->planes = (struct planes){0};
  video->cards->free(video->card);
  video->card = NULL;
  video->cards = NULL;
  int opened =
      open_decoder(video, video->format->streams[video->stream]->codecpar, video->threads);
  if (opened < 0) {
    /* No decoder at all: receive_picture fails from here on. */
    avcodec_free_context(&video->context);
    video->decoder = DECODER_CARD;
    return FAILED;
  }
  return 1;
}

/* Moves to the last keyframe at or before `time_ms`; what comes before the
 * time is the caller's to skip. */
int backcord_video_seek(struct backcord_video *video, int64_t time_ms) {
  int64_t target = video->start + time_ms * (AV_TIME_BASE / 1000);
  /* A read given up on to move here isn't what the file's end gives later. */
  video->io->error = 0;
  if (avformat_seek_file(video->format, -1, INT64_MIN, target, target, 0) < 0) return FAILED;
  if (video->context) avcodec_flush_buffers(video->context);
  if (video->sound_context) avcodec_flush_buffers(video->sound_context);
  video->vpx_iter = NULL;
#ifdef BACKCORD_HEVC
  if (video->hevc) backcord_hevc_flush(video->hevc);
#endif
  if (video->card) video->cards->flush(video->card);
  if (video->dav1d) {
    dav1d_data_unref(&video->dav1d_pending);
    if (video->dav1d_holds) {
      dav1d_picture_unref(&video->dav1d_picture);
      video->dav1d_holds = 0;
    }
    dav1d_flush(video->dav1d);
  }
  video->planes = (struct planes){0};
  drop_held(video);
  video->read_all = 0;
  video->sent_all = 0;
  return 0;
}
