/* Direct DRM/KMS dumb-buffer display backend for Tenrin's start-up screen.
 *
 * Draws straight to every connected display via libdrm in its preferred mode
 * (the exact mode Hyprland picks by default), follows GPU hotplug from
 * simpledrm to the real graphics driver, and hands the active framebuffers off
 * with DRM_IOCTL_MODE_CLOSEFB (Linux 6.8+) so Hyprland's AQ_SPLASH_ADOPT keeps
 * the picture on screen with zero modeset and zero black blink.
 */

#ifndef TENRIN_DRM_DISPLAY_H
#define TENRIN_DRM_DISPLAY_H

#include <drm.h>
#include <drm_fourcc.h>
#include <drm_mode.h>
#include <sys/mman.h>
#include <xf86drm.h>
#include <xf86drmMode.h>

#include "start-up.h"

#define DRM_MAX_CARDS 4
#define DRM_MAX_OUTPUTS 8

struct drm_buf {
	uint32_t handle;
	uint32_t fb_id;
	uint32_t pitch;
	uint64_t size;
	void *map;
	cairo_surface_t *surface;
	cairo_t *cr;
};

struct drm_output {
	uint32_t conn_id;
	uint32_t crtc_id;
	drmModeModeInfo mode;
	int width, height;
	struct drm_buf bufs[2];
	int front; /* -1 until first scanout, then 0 or 1 */
	bool cursor_off;
};

struct drm_card {
	int fd;
	char name[32];
	bool simple; /* firmware/simpledrm driver: superseded once a real GPU arrives */
	struct drm_output outputs[DRM_MAX_OUTPUTS];
	int output_count;
};

struct drm_display {
	struct drm_card cards[DRM_MAX_CARDS];
	int card_count;
	int tty;
	bool active;
	bool handed_off;
};

typedef void (*drm_draw_fn)(cairo_t *cr, int width, int height, void *ctx);

/* Pick the mode Hyprland will choose by default ("preferred"), so AQ_SPLASH_ADOPT
 * keeps the scanout buffer with zero modeset. If the CRTC is already showing a
 * preferred mode, keep that exact one; otherwise pick the first preferred mode,
 * or the first listed mode if none is marked preferred. */
static bool drm_choose_mode(const drmModeModeInfo *modes, int count,
			    const drmModeModeInfo *current, drmModeModeInfo *out)
{
	int i;

	if (!modes || count <= 0)
		return false;
	if (current && current->hdisplay > 0 && current->vdisplay > 0) {
		for (i = 0; i < count; i++) {
			if ((modes[i].type & DRM_MODE_TYPE_PREFERRED) &&
			    !memcmp(&modes[i], current, sizeof *current)) {
				*out = modes[i];
				return true;
			}
		}
	}
	for (i = 0; i < count; i++) {
		if (modes[i].type & DRM_MODE_TYPE_PREFERRED) {
			*out = modes[i];
			return true;
		}
	}
	*out = modes[0];
	return true;
}

static bool drm_is_simple_driver(int fd)
{
	drmVersion *v = drmGetVersion(fd);
	bool simple = false;

	if (v) {
		if (v->name &&
		    (!strcmp(v->name, "simpledrm") || !strcmp(v->name, "efidrm") ||
		     !strcmp(v->name, "vesadrm") || !strcmp(v->name, "ofdrm")))
			simple = true;
		drmFreeVersion(v);
	}
	return simple;
}

static void drm_buf_destroy(int fd, struct drm_buf *b, bool handoff)
{
	struct drm_mode_destroy_dumb dreq;

	if (b->cr)
		cairo_destroy(b->cr);
	if (b->surface)
		cairo_surface_destroy(b->surface);
	if (b->map && b->map != MAP_FAILED)
		munmap(b->map, (size_t)b->size);
	if (b->fb_id) {
		bool closed = false;

		if (handoff) {
#ifdef DRM_IOCTL_MODE_CLOSEFB
			struct drm_mode_closefb cfb = { .fb_id = b->fb_id, .pad = 0 };
			closed = ioctl(fd, DRM_IOCTL_MODE_CLOSEFB, &cfb) == 0;
#endif
		}
		if (!closed)
			drmModeRmFB(fd, b->fb_id);
	}
	if (b->handle) {
		memset(&dreq, 0, sizeof dreq);
		dreq.handle = b->handle;
		ioctl(fd, DRM_IOCTL_MODE_DESTROY_DUMB, &dreq);
	}
	memset(b, 0, sizeof *b);
}

static bool drm_buf_create(int fd, int width, int height, struct drm_buf *b)
{
	struct drm_mode_create_dumb creq;
	struct drm_mode_map_dumb mreq;
	uint32_t handles[4] = { 0 }, pitches[4] = { 0 }, offsets[4] = { 0 };

	memset(b, 0, sizeof *b);
	memset(&creq, 0, sizeof creq);
	creq.width = (uint32_t)width;
	creq.height = (uint32_t)height;
	creq.bpp = 32;
	if (ioctl(fd, DRM_IOCTL_MODE_CREATE_DUMB, &creq) < 0)
		return false;
	b->handle = creq.handle;
	b->pitch = creq.pitch;
	b->size = creq.size;

	handles[0] = b->handle;
	pitches[0] = b->pitch;
	if (drmModeAddFB2(fd, (uint32_t)width, (uint32_t)height, DRM_FORMAT_XRGB8888,
			  handles, pitches, offsets, &b->fb_id, 0) != 0 &&
	    drmModeAddFB(fd, (uint32_t)width, (uint32_t)height, 24, 32, b->pitch,
			 b->handle, &b->fb_id) != 0)
		goto fail;

	memset(&mreq, 0, sizeof mreq);
	mreq.handle = b->handle;
	if (ioctl(fd, DRM_IOCTL_MODE_MAP_DUMB, &mreq) < 0)
		goto fail;
	b->map = mmap(NULL, (size_t)b->size, PROT_READ | PROT_WRITE, MAP_SHARED, fd,
		      (off_t)mreq.offset);
	if (b->map == MAP_FAILED) {
		b->map = NULL;
		goto fail;
	}
	b->surface = cairo_image_surface_create_for_data(b->map, CAIRO_FORMAT_ARGB32,
							 width, height, (int)b->pitch);
	if (cairo_surface_status(b->surface) != CAIRO_STATUS_SUCCESS)
		goto fail;
	b->cr = cairo_create(b->surface);
	return true;
fail:
	drm_buf_destroy(fd, b, false);
	return false;
}

static void drm_card_close(struct drm_card *c, bool handoff)
{
	int i;

	if (c->fd < 0)
		return;
	for (i = 0; i < c->output_count; i++) {
		struct drm_output *o = &c->outputs[i];
		int active = handoff ? o->front : -1;

		if (handoff)
			drmModeSetCursor(c->fd, o->crtc_id, 0, 0, 0);
		drm_buf_destroy(c->fd, &o->bufs[0], active == 0);
		drm_buf_destroy(c->fd, &o->bufs[1], active == 1);
	}
	drmDropMaster(c->fd);
	close(c->fd);
	c->fd = -1;
	c->output_count = 0;
}

/* Prepare a card for handoff without closing c->fd yet: CLOSEFB keeps the active
 * scanout FB pinned on the CRTC, drmDropMaster lets Hyprland become master, and
 * keeping c->fd open as a non-master client prevents drm_lastclose() from
 * restoring fbcon over our picture before Hyprland opens the device. */
static void drm_card_handoff_prepare(struct drm_card *c)
{
	int i;

	if (c->fd < 0)
		return;
	for (i = 0; i < c->output_count; i++) {
		struct drm_output *o = &c->outputs[i];
		int active = o->front;

		drmModeSetCursor(c->fd, o->crtc_id, 0, 0, 0);
		drm_buf_destroy(c->fd, &o->bufs[0], active == 0);
		drm_buf_destroy(c->fd, &o->bufs[1], active == 1);
	}
	c->output_count = 0;
	drmDropMaster(c->fd);
}

static bool drm_crtc_used(const struct drm_card *c, uint32_t crtc_id)
{
	int i;

	for (i = 0; i < c->output_count; i++)
		if (c->outputs[i].crtc_id == crtc_id)
			return true;
	return false;
}

static uint32_t drm_pick_crtc(struct drm_card *c, const drmModeRes *res,
			      const drmModeConnector *conn)
{
	int i, j;

	if (conn->encoder_id) {
		drmModeEncoder *enc = drmModeGetEncoder(c->fd, conn->encoder_id);
		if (enc) {
			uint32_t cur = enc->crtc_id;
			drmModeFreeEncoder(enc);
			if (cur && !drm_crtc_used(c, cur))
				return cur;
		}
	}
	for (i = 0; i < conn->count_encoders; i++) {
		drmModeEncoder *enc = drmModeGetEncoder(c->fd, conn->encoders[i]);
		if (!enc)
			continue;
		for (j = 0; j < res->count_crtcs; j++) {
			if ((enc->possible_crtcs & (1u << j)) &&
			    !drm_crtc_used(c, res->crtcs[j])) {
				uint32_t id = res->crtcs[j];
				drmModeFreeEncoder(enc);
				return id;
			}
		}
		drmModeFreeEncoder(enc);
	}
	return 0;
}

static bool drm_card_open(const char *name, struct drm_card *c)
{
	char rel[64], abs_path[80];
	uint64_t dumb = 0;
	drmModeRes *res;
	int fd, i;

	memset(c, 0, sizeof *c);
	c->fd = -1;
	if (strlen(name) >= sizeof c->name)
		return false;
	if (snprintf(rel, sizeof rel, "dri/%s", name) >= (int)sizeof rel ||
	    snprintf(abs_path, sizeof abs_path, "/dev/dri/%s", name) >= (int)sizeof abs_path)
		return false;
	fd = open_at_or(start_up_dir_dev, rel, abs_path, O_RDWR | O_CLOEXEC);
	if (fd < 0)
		return false;
	if (drmGetCap(fd, DRM_CAP_DUMB_BUFFER, &dumb) != 0 || !dumb) {
		close(fd);
		return false;
	}
	/* Need DRM master to commit modes and hand off. */
	if (drmSetMaster(fd) != 0) {
		close(fd);
		return false;
	}
	res = drmModeGetResources(fd);
	if (!res || res->count_connectors == 0 || res->count_crtcs == 0) {
		if (res)
			drmModeFreeResources(res);
		close(fd);
		return false;
	}

	c->fd = fd;
	snprintf(c->name, sizeof c->name, "%.*s", (int)sizeof c->name - 1, name);
	c->simple = drm_is_simple_driver(fd);

	for (i = 0; i < res->count_connectors && c->output_count < DRM_MAX_OUTPUTS; i++) {
		drmModeConnector *conn = drmModeGetConnector(fd, res->connectors[i]);
		drmModeModeInfo chosen, current;
		bool have_current = false;
		uint32_t crtc_id;
		struct drm_output *o;

		if (!conn)
			continue;
		if (conn->connection != DRM_MODE_CONNECTED || conn->count_modes == 0) {
			drmModeFreeConnector(conn);
			continue;
		}
		crtc_id = drm_pick_crtc(c, res, conn);
		if (!crtc_id) {
			drmModeFreeConnector(conn);
			continue;
		}
		memset(&current, 0, sizeof current);
		{
			drmModeCrtc *crtc = drmModeGetCrtc(fd, crtc_id);
			if (crtc) {
				if (crtc->mode_valid) {
					current = crtc->mode;
					have_current = true;
				}
				drmModeFreeCrtc(crtc);
			}
		}
		if (!drm_choose_mode(conn->modes, conn->count_modes,
				     have_current ? &current : NULL, &chosen)) {
			drmModeFreeConnector(conn);
			continue;
		}

		o = &c->outputs[c->output_count];
		memset(o, 0, sizeof *o);
		o->conn_id = conn->connector_id;
		o->crtc_id = crtc_id;
		o->mode = chosen;
		o->width = (int)chosen.hdisplay;
		o->height = (int)chosen.vdisplay;
		o->front = -1;
		drmModeFreeConnector(conn);

		if (!drm_buf_create(fd, o->width, o->height, &o->bufs[0]) ||
		    !drm_buf_create(fd, o->width, o->height, &o->bufs[1])) {
			drm_buf_destroy(fd, &o->bufs[0], false);
			drm_buf_destroy(fd, &o->bufs[1], false);
			continue;
		}
		c->output_count++;
	}
	drmModeFreeResources(res);

	if (c->output_count == 0) {
		drmDropMaster(c->fd);
		close(c->fd);
		c->fd = -1;
		return false;
	}
	return true;
}

static bool drm_card_alive(const struct drm_card *c)
{
	struct stat st;
	drmModeRes *res;

	if (c->fd < 0)
		return false;
	if (fstat(c->fd, &st) != 0 || st.st_nlink == 0)
		return false;
	res = drmModeGetResources(c->fd);
	if (!res)
		return false;
	drmModeFreeResources(res);
	return true;
}

/* Scan /dev/dri/card* for connected outputs; returns true if the set of cards
 * changed (a new GPU arrived, simpledrm was replaced by a real GPU, or a card
 * went away). */
static bool drm_scan(struct drm_display *d)
{
	DIR *dir;
	struct dirent *ent;
	bool changed = false;
	bool have_real = false;
	int i;

	/* Drop dead cards first. */
	for (i = 0; i < d->card_count; i++) {
		if (!drm_card_alive(&d->cards[i])) {
			drm_card_close(&d->cards[i], false);
			d->cards[i] = d->cards[--d->card_count];
			i--;
			changed = true;
		} else if (!d->cards[i].simple) {
			have_real = true;
		}
	}

	dir = opendir_at_or(start_up_dir_dev, "dri", "/dev/dri");
	if (dir) {
		while ((ent = readdir(dir)) && d->card_count < DRM_MAX_CARDS) {
			struct drm_card card;
			bool already = false;

			if (strncmp(ent->d_name, "card", 4))
				continue;
			for (i = 0; i < d->card_count; i++)
				if (!strcmp(d->cards[i].name, ent->d_name))
					already = true;
			if (already)
				continue;
			if (!drm_card_open(ent->d_name, &card))
				continue;
			if (card.simple && have_real) {
				drm_card_close(&card, false);
				continue;
			}
			if (!card.simple)
				have_real = true;
			d->cards[d->card_count++] = card;
			changed = true;
		}
		closedir(dir);
	}

	/* Once a real GPU is active, drop any simpledrm card it replaced. */
	if (have_real) {
		for (i = 0; i < d->card_count; i++) {
			if (d->cards[i].simple) {
				drm_card_close(&d->cards[i], false);
				d->cards[i] = d->cards[--d->card_count];
				i--;
				changed = true;
			}
		}
	}

	d->active = d->card_count > 0;
	if (d->active && d->tty < 0) {
		d->tty = open_tty_console();
		if (d->tty >= 0)
			ioctl(d->tty, KDSETMODE, KD_GRAPHICS);
	}
	return changed;
}

static bool drm_open(struct drm_display *d)
{
	memset(d, 0, sizeof *d);
	d->tty = -1;
	drm_scan(d);
	return d->active;
}

/* Draw and scan out on every connected output. Returns false if every output
 * failed to commit (e.g. card unplugged). */
static bool drm_present(struct drm_display *d, drm_draw_fn draw, void *ctx)
{
	bool any = false;
	int c, o;

	for (c = 0; c < d->card_count; c++) {
		struct drm_card *card = &d->cards[c];

		for (o = 0; o < card->output_count; o++) {
			struct drm_output *out = &card->outputs[o];
			int next = (out->front == 0) ? 1 : 0;
			struct drm_buf *buf = &out->bufs[next];

			draw(buf->cr, out->width, out->height, ctx);
			cairo_surface_flush(buf->surface);
			if (!out->cursor_off) {
				drmModeSetCursor(card->fd, out->crtc_id, 0, 0, 0);
				out->cursor_off = true;
			}
			if (drmModeSetCrtc(card->fd, out->crtc_id, buf->fb_id, 0, 0,
					   &out->conn_id, 1, &out->mode) == 0) {
				drmModeDirtyFB(card->fd, buf->fb_id, NULL, 0);
				out->front = next;
				any = true;
			}
		}
	}
	return any;
}

/* Hand all lit outputs over to Hyprland: close active FBs with CLOSEFB so the
 * CRTCs stay lit, drop DRM master, and leave the console in KD_GRAPHICS.
 * Keeps card fds open (as non-master) until drm_handoff_finish() so the kernel
 * does not run drm_lastclose() and restore a blank fbcon before Hyprland opens
 * the DRM device. */
static void drm_handoff_prepare(struct drm_display *d)
{
	int c;

	if (d->handed_off)
		return;
	for (c = 0; c < d->card_count; c++)
		drm_card_handoff_prepare(&d->cards[c]);
	d->active = false;
	d->handed_off = true;
	if (d->tty >= 0) {
		close(d->tty);
		d->tty = -1;
	}
}

static void drm_handoff_finish(struct drm_display *d)
{
	int c;

	for (c = 0; c < d->card_count; c++) {
		if (d->cards[c].fd >= 0) {
			close(d->cards[c].fd);
			d->cards[c].fd = -1;
		}
	}
	d->card_count = 0;
}

static void drm_close(struct drm_display *d, bool keep_graphics)
{
	int c;

	for (c = 0; c < d->card_count; c++)
		drm_card_close(&d->cards[c], false);
	d->card_count = 0;
	d->active = false;
	if (d->tty >= 0) {
		if (!keep_graphics)
			ioctl(d->tty, KDSETMODE, KD_TEXT);
		close(d->tty);
		d->tty = -1;
	}
}

#endif
