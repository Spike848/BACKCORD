/* Cameras through libwebrtc's video capture module, inside BACKCORD's libwebrtc
 * archive: V4L2 on Linux, and DirectShow on Windows. Frames arrive raw from
 * the device (YUY2, MJPEG, NV12 and so on), on the module's own capture
 * thread, and come out as I420 planes in buffers this camera reuses for every
 * frame. */
#include <stdint.h>
#include <string.h>

#include <algorithm>
#include <memory>
#include <vector>

#include "common_video/libyuv/include/webrtc_libyuv.h"
#include "libyuv/convert.h"
#include "libyuv/scale.h"
#include "modules/video_capture/raw_video_sink_interface.h"
#include "modules/video_capture/video_capture.h"
#include "modules/video_capture/video_capture_factory.h"

extern "C" {

/* The same layout as decode.c's: planes valid until the callback returns. */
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

typedef void (*backcord_camera_frame)(void *user, const struct backcord_picture *picture);

/* One of a device's modes, as camera.rs chooses among them: its size, its
 * most frames a second (0 when the device doesn't say), whether it comes
 * as MJPEG, and its format's name. */
struct backcord_camera_mode {
  int width;
  int height;
  int fps;
  int mjpeg;
  const char *format;
};

/* Picks the mode to film at from `count` of them, for at most `width` by
 * `height` at `fps`: its index, or -1 for none. */
typedef int (*backcord_camera_choose)(const struct backcord_camera_mode *modes, int count,
                                      int width, int height, int fps);

/* JPEG's full range (0-255) brought into the limited range, in place: 16-235
 * for `count` bytes of brightness, 16-240 for colour (`chroma`). In 16-bit
 * sums and with no table, so the compiler does many bytes at once.
 *
 * Brightness is 16 + value * 219 / 255, and colour 128 + (value - 128) * 224
 * / 255, each rounded to the nearest. Colour's two constants are taken into
 * the sum, where nothing is negative: 128 * 255 - 128 * 224 + 127 is 4095. The
 * largest sum is 61215, and (n + 1 + n / 256) / 256 is n / 255 rounded down for
 * every n below 65535. camera.rs's test holds every value to the plain sums. */
void backcord_camera_limit_range(unsigned char *bytes, size_t count, int chroma) {
  const uint16_t range = chroma ? 224 : 219;
  const uint16_t added = chroma ? 4095 : 127;
  const uint16_t lowest = chroma ? 0 : 16;
  for (size_t at = 0; at < count; at++) {
    uint16_t sum = (uint16_t)(bytes[at] * range + added);
    uint16_t share = (uint16_t)(sum + 1 + (sum >> 8)) >> 8;
    bytes[at] = (unsigned char)(lowest + share);
  }
}

}  // extern "C"

namespace {

/* An I420 picture of one size, allocated once. */
struct Planes {
  int width = 0;
  int height = 0;
  std::vector<uint8_t> data;

  void resize(int w, int h) {
    if (w == width && h == height) return;
    width = w;
    height = h;
    data.assign((size_t)w * h + 2 * (size_t)((w + 1) / 2) * ((h + 1) / 2), 0);
  }
  uint8_t *y() { return data.data(); }
  uint8_t *u() { return y() + (size_t)width * height; }
  uint8_t *v() { return u() + (size_t)((width + 1) / 2) * ((height + 1) / 2); }
  int chroma_stride() const { return (width + 1) / 2; }

  backcord_picture picture() {
    return backcord_picture{width, height, y(), u(), v(), width, chroma_stride(), chroma_stride()};
  }

  /* JPEG's full range (0-255) brought into the limited range (16-235, and
   * 16-240 for colour) every other format comes in and the encoders
   * announce, so a camera's colours stay the same whichever format its
   * resolution takes: webcams send their larger sizes as MJPEG, which
   * libyuv decodes without changing the range. */
  void limit_range() {
    size_t luma = (size_t)width * height;
    backcord_camera_limit_range(y(), luma, 0);
    backcord_camera_limit_range(u(), data.size() - luma, 1);
  }
};

class Sink : public webrtc::RawVideoSinkInterface {
 public:
  Sink(int max_width, int max_height, backcord_camera_frame frame, void *user)
      : max_width_(max_width), max_height_(max_height), frame_(frame), user_(user) {}

  int32_t OnRawFrame(uint8_t *data, size_t length,
                     const webrtc::VideoCaptureCapability &info,
                     webrtc::VideoRotation, int64_t) override {
    int width = info.width;
    int height = std::abs(info.height);
    if (width <= 0 || height <= 0) return -1;
    // libwebrtc hands a raw frame over without checking its length: one a
    // device cut short would be read past its end. MJPEG says its own size.
    if (info.videoType == webrtc::VideoType::kUnknown) return -1;
    if (info.videoType != webrtc::VideoType::kMJPEG &&
        length < webrtc::CalcBufferSize(info.videoType, width, height)) {
      return -1;
    }
    converted_.resize(width, height);
    // Devices fill in the size of formats such as YUY2 themselves.
    int failed = libyuv::ConvertToI420(
        data, length, converted_.y(), converted_.width, converted_.u(),
        converted_.chroma_stride(), converted_.v(), converted_.chroma_stride(), 0, 0,
        width, info.height, width, height, libyuv::kRotate0,
        webrtc::ConvertVideoType(info.videoType));
    if (failed) return -1;
    // A capture larger than asked is scaled down to fit, keeping its shape,
    // at even sizes as encoders want.
    double scale = std::min({1.0, (double)max_width_ / width, (double)max_height_ / height});
    int fit_width = std::max(2, (int)(width * scale) & ~1);
    int fit_height = std::max(2, (int)(height * scale) & ~1);
    bool jpeg = info.videoType == webrtc::VideoType::kMJPEG;
    backcord_picture picture;
    if (fit_width == width && fit_height == height) {
      if (jpeg) converted_.limit_range();
      picture = converted_.picture();
    } else {
      scaled_.resize(fit_width, fit_height);
      libyuv::I420Scale(converted_.y(), converted_.width, converted_.u(),
                        converted_.chroma_stride(), converted_.v(),
                        converted_.chroma_stride(), width, height, scaled_.y(),
                        scaled_.width, scaled_.u(), scaled_.chroma_stride(), scaled_.v(),
                        scaled_.chroma_stride(), fit_width, fit_height,
                        libyuv::kFilterBox);
      // After scaling, over fewer pixels.
      if (jpeg) scaled_.limit_range();
      picture = scaled_.picture();
    }
    frame_(user_, &picture);
    return 0;
  }

 private:
  int max_width_;
  int max_height_;
  backcord_camera_frame frame_;
  void *user_;
  Planes converted_;
  Planes scaled_;
};

/* A name for a capture format, for the log. */
const char *format_name(webrtc::VideoType type) {
  switch (type) {
    case webrtc::VideoType::kI420: return "I420";
    case webrtc::VideoType::kIYUV: return "IYUV";
    case webrtc::VideoType::kNV12: return "NV12";
    case webrtc::VideoType::kYUY2: return "YUY2";
    case webrtc::VideoType::kUYVY: return "UYVY";
    case webrtc::VideoType::kYV12: return "YV12";
    case webrtc::VideoType::kMJPEG: return "MJPEG";
    case webrtc::VideoType::kRGB24: return "RGB24";
    case webrtc::VideoType::kARGB: return "ARGB";
    case webrtc::VideoType::kBGRA: return "BGRA";
    default: return "other";
  }
}

}  // namespace

struct backcord_camera {
  webrtc::scoped_refptr<webrtc::VideoCaptureModule> module;
  std::unique_ptr<Sink> sink;
};

extern "C" {

typedef void (*backcord_camera_each)(void *user, const char *name, const char *id);

/* Calls `each` with the name and the id that opens it of each camera on this
 * system, from one look at the devices. */
void backcord_camera_list(backcord_camera_each each, void *user) {
  std::unique_ptr<webrtc::VideoCaptureModule::DeviceInfo> info(
      webrtc::VideoCaptureFactory::CreateDeviceInfo());
  if (!info) return;
  uint32_t count = info->NumberOfDevices();
  for (uint32_t index = 0; index < count; index++) {
    char name[256] = {0};
    char id[1024] = {0};
    if (info->GetDeviceName(index, name, sizeof name, id, sizeof id) == 0) {
      each(user, name, id);
    }
  }
}

/* Opens the camera with `id` and calls `frame` with each picture, at most
 * `width` by `height` and `fps` a second, until backcord_camera_close. The
 * mode it films in is the one `choose` picks from the device's; a device
 * that lists none, or none picked, is asked for `width` by `height`. */
struct backcord_camera *backcord_camera_open(const char *id, int width, int height, int fps,
                                             backcord_camera_choose choose,
                                             backcord_camera_frame frame, void *user) {
  std::unique_ptr<webrtc::VideoCaptureModule::DeviceInfo> info(
      webrtc::VideoCaptureFactory::CreateDeviceInfo());
  if (!info) return nullptr;
  webrtc::VideoCaptureCapability chosen;
  chosen.width = width;
  chosen.height = height;
  chosen.maxFPS = fps;
  std::vector<webrtc::VideoCaptureCapability> modes;
  std::vector<backcord_camera_mode> listed;
  int32_t count = info->NumberOfCapabilities(id);
  for (int32_t index = 0; index < count; index++) {
    webrtc::VideoCaptureCapability mode;
    if (info->GetCapability(id, index, mode) == 0 && mode.width > 0 && mode.height > 0) {
      modes.push_back(mode);
      listed.push_back(backcord_camera_mode{mode.width, std::abs(mode.height), mode.maxFPS,
                                            mode.videoType == webrtc::VideoType::kMJPEG,
                                            format_name(mode.videoType)});
    }
  }
  if (!modes.empty()) {
    int picked = choose(listed.data(), (int)listed.size(), width, height, fps);
    if (picked >= 0 && picked < (int)modes.size()) chosen = modes[(size_t)picked];
  }
  chosen.maxFPS = std::min(chosen.maxFPS > 0 ? chosen.maxFPS : fps, fps);

  auto camera = std::make_unique<backcord_camera>();
  camera->module = webrtc::VideoCaptureFactory::Create(id);
  if (!camera->module) return nullptr;
  camera->sink = std::make_unique<Sink>(width, height, frame, user);
  camera->module->RegisterCaptureDataCallback(camera->sink.get());
  if (camera->module->StartCapture(chosen) != 0) {
    camera->module->DeRegisterCaptureDataCallback();
    return nullptr;
  }
  return camera.release();
}

/* Stops capturing: no frame arrives once this returns. */
void backcord_camera_close(struct backcord_camera *camera) {
  if (!camera) return;
  camera->module->StopCapture();
  camera->module->DeRegisterCaptureDataCallback();
  delete camera;
}

}  // extern "C"
