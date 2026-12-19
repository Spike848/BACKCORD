/* Showing a picture at the size it's shown: an I420 picture scaled and
 * converted to RGBA through the libyuv inside BACKCORD's libwebrtc archive, into
 * buffers the caller keeps, so no frame needs a buffer of its own. */
#include <stddef.h>

#include "libyuv/convert_argb.h"
#include "libyuv/scale.h"
#include "libyuv/scale_argb.h"

/* The same layout as decode.c's. */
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

/* Scales `picture` into `scratch`, an I420 buffer of `width` by `height`,
 * unless it's that size already (averaging every pixel it covers, so a
 * picture shown smaller stays sharp rather than aliased), and converts it to RGBA in `rgba`, whose
 * rows are `stride` bytes apart. */
void backcord_i420_to_rgba(const struct backcord_picture *picture, unsigned char *scratch,
                       unsigned char *rgba, int stride, int width, int height, int bt709) {
  const unsigned char *y = picture->y, *u = picture->u, *v = picture->v;
  int y_stride = picture->y_stride, u_stride = picture->u_stride, v_stride = picture->v_stride;
  if (picture->width != width || picture->height != height) {
    int chroma = (width + 1) / 2;
    unsigned char *sy = scratch;
    unsigned char *su = sy + (size_t)width * height;
    unsigned char *sv = su + (size_t)chroma * ((height + 1) / 2);
    I420Scale(y, y_stride, u, u_stride, v, v_stride, picture->width, picture->height, sy,
              width, su, chroma, sv, chroma, width, height, kFilterBox);
    y = sy;
    u = su;
    v = sv;
    y_stride = width;
    u_stride = chroma;
    v_stride = chroma;
  }
  /* libyuv's ABGR is R, G, B, A in memory: its ARGB with U and V swapped.
   * The colours are interpolated between chroma samples, as a GPU shows
   * them, rather than repeated over each 2x2 block, which leaves coloured
   * text and edges blocky. */
  I420ToARGBMatrixFilter(y, y_stride, v, v_stride, u, u_stride, rgba, stride,
                         bt709 ? &kYvuH709Constants : &kYvuI601Constants, width, height,
                         kFilterBilinear);
}

/* Scales `picture` to `width` by `height` into planes the caller keeps,
 * averaging every pixel each covers: a camera sent smaller than it films,
 * as libwebrtc's video adapter scales it. */
void backcord_i420_scale(const struct backcord_picture *picture, unsigned char *y, int y_stride,
                         unsigned char *u, int u_stride, unsigned char *v, int v_stride,
                         int width, int height) {
  I420Scale(picture->y, picture->y_stride, picture->u, picture->u_stride, picture->v,
            picture->v_stride, picture->width, picture->height, y, y_stride, u, u_stride, v,
            v_stride, width, height, kFilterBox);
}

/* BT.709's luma of a pixel, B, G, R in memory, in the limited range. */
static inline unsigned char luma709(const unsigned char *pixel) {
  return (unsigned char)((47 * pixel[2] + 157 * pixel[1] + 16 * pixel[0] + (16 << 8) + 128) >> 8);
}

/* BT.709's luma of each of a row's `width` pixels. */
static void luma709_row(const unsigned char *pixels, unsigned char *luma, int width) {
  for (int column = 0; column < width; column++) {
    luma[column] = luma709(pixels + column * 4);
  }
}

/* BT.709's colour of a 2x2 block, from its four pixels' average. */
static inline void chroma709(const unsigned char *a, const unsigned char *b, const unsigned char *c,
                             const unsigned char *d, unsigned char *u, unsigned char *v) {
  int blue = a[0] + b[0] + c[0] + d[0];
  int green = a[1] + b[1] + c[1] + d[1];
  int red = a[2] + b[2] + c[2] + d[2];
  *u = (unsigned char)((112 * blue - 86 * green - 26 * red + (128 << 10) + 512) >> 10);
  *v = (unsigned char)((112 * red - 102 * green - 10 * blue + (128 << 10) + 512) >> 10);
}

/* An ARGB picture (B, G, R, A in memory, as captured), `source_width` by
 * `source_height` with rows `source_stride` bytes apart, as I420 of `width`
 * by `height` in BT.709's limited range, which libyuv converts from but not
 * to. A smaller size is scaled first, in ARGB through `scratch` (`width` by
 * `height` by 4 bytes), so the conversion runs over the pixels sent. */
void backcord_argb_to_h420(const unsigned char *argb, int source_stride, int source_width,
                           int source_height, unsigned char *scratch, unsigned char *y,
                           int y_stride, unsigned char *u, int u_stride, unsigned char *v,
                           int v_stride, int width, int height) {
  int stride = source_stride;
  if (source_width != width || source_height != height) {
    ARGBScale(argb, source_stride, source_width, source_height, scratch, width * 4, width, height,
              kFilterBox);
    argb = scratch;
    stride = width * 4;
  }
  for (int row = 0; row < height; row += 2) {
    const unsigned char *top = argb + (size_t)row * stride;
    const unsigned char *bottom = row + 1 < height ? top + stride : top;
    unsigned char *y_top = y + (size_t)row * y_stride;
    unsigned char *y_bottom = row + 1 < height ? y_top + y_stride : y_top;
    unsigned char *u_row = u + (size_t)(row / 2) * u_stride;
    unsigned char *v_row = v + (size_t)(row / 2) * v_stride;
    /* Luma a row at a time, and colour a pair of columns at a time with no
     * branch inside: loops the compiler turns into vector code, a frame of
     * a 1080p60 share being two million pixels. */
    luma709_row(top, y_top, width);
    if (y_bottom != y_top) {
      luma709_row(bottom, y_bottom, width);
    }
    int pairs = width / 2;
    for (int pair = 0; pair < pairs; pair++) {
      const unsigned char *a = top + pair * 8, *c = bottom + pair * 8;
      chroma709(a, a + 4, c, c + 4, u_row + pair, v_row + pair);
    }
    /* An odd last column, its own pair. */
    if (width & 1) {
      const unsigned char *a = top + (width - 1) * 4, *c = bottom + (width - 1) * 4;
      chroma709(a, a, c, c, u_row + pairs, v_row + pairs);
    }
  }
}
