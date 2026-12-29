/*
 * The thin C layer between dav1d and phonon-core (av1.rs): Rust sees three plain
 * functions instead of dav1d's structs (Dav1dSettings, Dav1dPicture, ...), whose layout
 * it would otherwise have to copy exactly. Compiled by phonon-core's build.rs.
 *
 * One call decodes one AV1 still picture (a temporal unit of raw OBUs) in one thread,
 * with frame_size_limit as the cap on what the stream may claim (RULES 1: a size from
 * the air is checked before memory is spent on it).
 */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <dav1d/dav1d.h>

typedef struct PhononAv1 {
    Dav1dContext *c;   /* closed with the picture: never free a decoder under a live picture */
    Dav1dPicture pic;
} PhononAv1;

/*
 * Decode `len` bytes. keep_partial: output a damaged frame's rows decoded before the error
 * (Phonon's patch, DECISIONS E8). max_pixels: the largest width * height accepted.
 * Returns 0 and a picture in *out (free with phonon_av1_free), or a negative error: no
 * picture (refused, damaged without keep_partial, too large, not 8-bit).
 */
int phonon_av1_decode(const uint8_t *data, size_t len, int keep_partial, unsigned max_pixels,
                      PhononAv1 **out, int *w, int *h, int *layout) {
    *out = NULL;
    if (!len) return -1;
    Dav1dSettings s;
    dav1d_default_settings(&s);
    s.n_threads = 1;        /* the patch works in this mode only, and it is deterministic */
    s.max_frame_delay = 1;
    s.frame_size_limit = max_pixels;
    s.keep_partial = keep_partial ? 1 : 0;
    Dav1dContext *c = NULL;
    if (dav1d_open(&c, &s) < 0) return -2;
    Dav1dData d;
    memset(&d, 0, sizeof d);
    uint8_t *buf = dav1d_data_create(&d, len);
    if (!buf) { dav1d_close(&c); return -3; }
    memcpy(buf, data, len);

    Dav1dPicture pic;
    memset(&pic, 0, sizeof pic);
    int got = 0;
    /* feed until a picture comes out; a data error ends the feeding (with keep_partial
     * the damaged frame is still waiting in get_picture) */
    while (d.sz > 0) {
        int r = dav1d_send_data(c, &d);
        if (r < 0 && r != DAV1D_ERR(EAGAIN)) break;
        r = dav1d_get_picture(c, &pic);
        if (r == 0) { got = 1; break; }
        if (r != DAV1D_ERR(EAGAIN)) break;
    }
    if (!got && dav1d_get_picture(c, &pic) == 0) got = 1;
    dav1d_data_unref(&d);
    if (!got) { dav1d_close(&c); return -4; }

    if (pic.p.bpc != 8 || pic.p.w <= 0 || pic.p.h <= 0 ||
        (uint64_t)pic.p.w * (uint64_t)pic.p.h > max_pixels) {
        dav1d_picture_unref(&pic);
        dav1d_close(&c);
        return -5;
    }
    PhononAv1 *p = malloc(sizeof *p);
    if (!p) { dav1d_picture_unref(&pic); dav1d_close(&c); return -3; }
    p->c = c;
    p->pic = pic;
    *out = p;
    *w = pic.p.w;
    *h = pic.p.h;
    *layout = (int)pic.p.layout;   /* 0 = 4:0:0, 1 = 4:2:0, 2 = 4:2:2, 3 = 4:4:4 */
    return 0;
}

/* The size of a plane (0 = Y, 1 = U, 2 = V) in bytes, 0 if it has none. */
size_t phonon_av1_plane_size(const PhononAv1 *p, int plane, int *pw, int *ph) {
    const Dav1dPictureParameters *q = &p->pic.p;
    int cw = q->w, ch = q->h;
    if (plane > 0) {
        if (q->layout == DAV1D_PIXEL_LAYOUT_I400) { *pw = *ph = 0; return 0; }
        if (q->layout != DAV1D_PIXEL_LAYOUT_I444) cw = (cw + 1) >> 1;
        if (q->layout == DAV1D_PIXEL_LAYOUT_I420) ch = (ch + 1) >> 1;
    }
    *pw = cw;
    *ph = ch;
    return (size_t)cw * (size_t)ch;
}

/* Copy a plane into dst (row after row, no stride); cap = dst's size. Returns 0 or -1. */
int phonon_av1_plane(const PhononAv1 *p, int plane, uint8_t *dst, size_t cap) {
    int pw, ph;
    size_t n = phonon_av1_plane_size(p, plane, &pw, &ph);
    if (n == 0 || n > cap) return -1;
    const uint8_t *src = p->pic.data[plane];
    ptrdiff_t stride = p->pic.stride[plane > 0 ? 1 : 0];
    for (int r = 0; r < ph; r++)
        memcpy(dst + (size_t)r * pw, src + r * stride, (size_t)pw);
    return 0;
}

/* A decoder that lives on from frame to frame (video.rs). NULL: none. */
Dav1dContext *phonon_av1_open(unsigned max_pixels) {
    Dav1dSettings s;
    dav1d_default_settings(&s);
    s.n_threads = 1;
    s.max_frame_delay = 1;   /* one frame in, its picture out */
    s.frame_size_limit = max_pixels;
    Dav1dContext *c = NULL;
    return dav1d_open(&c, &s) < 0 ? NULL : c;
}

void phonon_av1_close(Dav1dContext *c) { if (c) dav1d_close(&c); }

/* The next frame's bytes; its picture in *out as phonon_av1_decode (free it before the decoder). Negative: none. */
int phonon_av1_push(Dav1dContext *c, const uint8_t *data, size_t len, PhononAv1 **out, int *w, int *h, int *layout) {
    *out = NULL;
    if (!len) return -1;
    Dav1dData d;
    memset(&d, 0, sizeof d);
    uint8_t *buf = dav1d_data_create(&d, len);
    if (!buf) return -3;
    memcpy(buf, data, len);
    Dav1dPicture pic;
    memset(&pic, 0, sizeof pic);
    int got = 0;
    while (d.sz > 0) {
        int r = dav1d_send_data(c, &d);
        if (r < 0 && r != DAV1D_ERR(EAGAIN)) { dav1d_data_unref(&d); break; }
        Dav1dPicture q;
        memset(&q, 0, sizeof q);
        r = dav1d_get_picture(c, &q);
        if (r == 0) {
            if (got) dav1d_picture_unref(&pic);
            pic = q;
            got = 1;
        } else if (r != DAV1D_ERR(EAGAIN)) { dav1d_data_unref(&d); break; }
    }
    if (!got) return -4;
    PhononAv1 *p = pic.p.bpc == 8 ? malloc(sizeof *p) : NULL;
    if (!p) { dav1d_picture_unref(&pic); return -5; }
    p->c = NULL;             /* (the decoder is not the picture's) */
    p->pic = pic;
    *out = p;
    *w = pic.p.w;
    *h = pic.p.h;
    *layout = (int)pic.p.layout;
    return 0;
}

void phonon_av1_free(PhononAv1 *p) {
    if (!p) return;
    dav1d_picture_unref(&p->pic);
    if (p->c) dav1d_close(&p->c);
    free(p);
}
