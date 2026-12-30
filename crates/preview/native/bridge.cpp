// Private ABI. A handle owns all LibRaw allocations; no LibRaw struct crosses into Rust.
#include "libraw/libraw.h"
#include <cstring>
#include <memory>

#ifdef _WIN32
using PathChar = wchar_t;
#else
using PathChar = char;
#endif

struct PreviewInfo {
    unsigned width, height, flip, length;
};

struct RawInfo {
    unsigned width, height, flip, count;
    char make[64], model[64];
    PreviewInfo thumbs[8];
};

static_assert(LIBRAW_THUMBNAIL_MAXCOUNT == 8, "Update the Rust and C++ metadata layout");

extern "C" {
int bh_open(const PathChar *path, RawInfo *info, LibRaw **out) noexcept {
    try {
        std::unique_ptr<LibRaw> raw(new LibRaw());
        int ret = raw->open_file(path);
        if (ret != LIBRAW_SUCCESS) return ret;
        auto &d = raw->imgdata;
        // Use the camera's default imaging area rather than the sensor margins.
        raw->adjust_to_raw_inset_crop(1);
        info->width = d.sizes.width;
        info->height = d.sizes.height;
        info->flip = d.sizes.flip;
        std::strncpy(info->make, d.idata.make, sizeof(info->make) - 1);
        std::strncpy(info->model, d.idata.model, sizeof(info->model) - 1);
        if (d.thumbs_list.thumbcount < 0 || d.thumbs_list.thumbcount > LIBRAW_THUMBNAIL_MAXCOUNT)
            return LIBRAW_DATA_ERROR;
        info->count = d.thumbs_list.thumbcount;
        for (unsigned i = 0; i < info->count; ++i) {
            const auto &item = d.thumbs_list.thumblist[i];
            info->thumbs[i] = {item.twidth, item.theight, item.tflip, item.tlength};
        }
        *out = raw.release();
        return 0;
    } catch (...) { return LIBRAW_UNSPECIFIED_ERROR; }
}

int bh_thumb(LibRaw *raw, int index, const unsigned char **bytes, unsigned *length) noexcept {
    try {
        const int ret = index < 0 ? raw->unpack_thumb() : raw->unpack_thumb_ex(index);
        if (ret) return ret;
        const auto &t = raw->imgdata.thumbnail;
        if (t.tformat != LIBRAW_THUMBNAIL_JPEG || !t.thumb || !t.tlength)
            return LIBRAW_UNSUPPORTED_THUMBNAIL;
        *bytes = reinterpret_cast<const unsigned char *>(t.thumb);
        *length = t.tlength;
        return 0;
    } catch (...) { return LIBRAW_UNSPECIFIED_ERROR; }
}

int bh_process(LibRaw *raw, int *width, int *height) noexcept {
    try {
        auto &params = raw->imgdata.params;
        params.use_camera_wb = 1;
        // Keep exposure stable when zooming from a camera JPEG into a dark RAW.
        params.no_auto_bright = 1;
        params.output_color = 1;
        params.output_bps = 8;
        params.user_qual = 0;  // bilinear for a fast inspection render
        int ret = raw->unpack();
        if (ret) return ret;
        ret = raw->dcraw_process();
        if (ret) return ret;
        int colors = 0, bits = 0;
        raw->get_mem_image_format(width, height, &colors, &bits);
        return colors == 3 && bits == 8 ? 0 : LIBRAW_NOT_IMPLEMENTED;
    } catch (...) { return LIBRAW_UNSPECIFIED_ERROR; }
}

int bh_copy(LibRaw *raw, unsigned char *pixels, size_t size) noexcept {
    try {
        int w, h, channels, bits;
        raw->get_mem_image_format(&w, &h, &channels, &bits);
        if (w <= 0 || h <= 0 || channels != 3 || bits != 8 ||
            static_cast<size_t>(w) * h * 3 != size) return LIBRAW_DATA_ERROR;
        return raw->copy_mem_image(pixels, w * 3, 0);
    } catch (...) { return LIBRAW_UNSPECIFIED_ERROR; }
}

const char *bh_error(int code) noexcept { return libraw_strerror(code); }
void bh_close(LibRaw *raw) noexcept { delete raw; }
}
