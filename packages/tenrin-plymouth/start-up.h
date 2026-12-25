/* The picture every start-up and shutdown screen shows, and the bare screen it
 * is drawn on.
 *
 * One program (tenrin-unlock) draws the whole start-up from the disk password
 * through switch-root until Hyprland adopts its DRM picture, and tenrin-cover
 * fades that exact picture into the desktop. Shutting down goes the other way.
 * Sharing the drawing is what keeps the name still between them.
 */

#ifndef TENRIN_START_UP_H
#define TENRIN_START_UP_H

#include <cairo/cairo.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <linux/fb.h>
#include <linux/kd.h>
#include <math.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

#define ASSET_DIR "/usr/share/tenrin/unlock"
/* When the cover went up, in milliseconds since the computer started. It is
 * there only while a start-up is being covered. */
#define START_UP_PATH "/run/tenrin/start-up"
/* Unix socket where the running start-up daemon accepts "handoff" right before
 * Hyprland starts. */
#define SPLASH_SOCK "/run/tenrin/splash.sock"
/* The cover never stays longer than this, whatever has gone wrong. Long enough
 * for a slow computer saving power: giving up just before the desktop is ready
 * shows black, then a half-drawn desktop. */
#define COVER_LIMIT_MS 40000
/* Longer once the desktop is running: only its bar and wallpaper are to come.
 * That is the desktop's own bar, along the top. */
#define DESKTOP_LIMIT_MS 50000

#define COL_FIELD 0x000000
#define COL_FOREGROUND 0xFFFFFF
#define COL_NAME 0xFF4F00
#define COL_SECONDARY 0xA0A0A0
#define COL_CORAL 0xF1A6A0

/* Pre-opened handles to /dev, /run and /sys so a daemon started in initramfs
 * keeps live access to them after switch-root moves those mounts into /sysroot.
 * Left at -1 for programs that only run on the real root. */
static int start_up_dir_dev = -1;
static int start_up_dir_run = -1;
static int start_up_dir_sys = -1;

static int open_at_or(int dir, const char *rel, const char *abs, int flags)
{
	if (dir >= 0)
		return openat(dir, rel, flags);
	return open(abs, flags);
}

static DIR *opendir_at_or(int dir, const char *rel, const char *abs)
{
	int fd;

	if (dir < 0)
		return opendir(abs);
	fd = openat(dir, rel, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
	if (fd < 0)
		return NULL;
	return fdopendir(fd);
}

struct screen {
	int fd;
	int tty;
	int width, height, stride;
	cairo_surface_t *draw;
	cairo_t *cr;
};

static uint64_t now_ms(void)
{
	struct timespec ts;
	clock_gettime(CLOCK_MONOTONIC, &ts);
	return (uint64_t)ts.tv_sec * 1000u + (uint64_t)ts.tv_nsec / 1000000u;
}

static void set_source(cairo_t *cr, uint32_t hex)
{
	cairo_set_source_rgb(cr, ((hex >> 16) & 255) / 255.0,
			     ((hex >> 8) & 255) / 255.0, (hex & 255) / 255.0);
}

/* Smooth ease-in-out curve for fading cleanly into the desktop. */
static double smooth(double x)
{
	x = fmax(0, fmin(1, x));
	return x * x * (3 - 2 * x);
}

/* --- framebuffer --- */

/* Tells systemd that the picture is up (or never will be), for what waits. */
static void ready(void)
{
	const char *path = getenv("NOTIFY_SOCKET");
	struct sockaddr_un addr;
	int fd;
	size_t len;

	if (!path || !path[0])
		return;
	fd = socket(AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC, 0);
	if (fd < 0)
		return;
	memset(&addr, 0, sizeof addr);
	addr.sun_family = AF_UNIX;
	len = strlen(path);
	if (len >= sizeof addr.sun_path) {
		close(fd);
		return;
	}
	if (path[0] == '@') {
		addr.sun_path[0] = 0;
		memcpy(addr.sun_path + 1, path + 1, len - 1);
		sendto(fd, "READY=1", 7, 0, (struct sockaddr *)&addr,
		       (socklen_t)(offsetof(struct sockaddr_un, sun_path) + len));
	} else {
		memcpy(addr.sun_path, path, len);
		sendto(fd, "READY=1", 7, 0, (struct sockaddr *)&addr, sizeof addr);
	}
	close(fd);
}

static int mkdir_p(const char *path)
{
	if (mkdir(path, 0755) == 0 || errno == EEXIST)
		return 0;
	return -1;
}

static void mark_start_up(bool on)
{
	int fd;
	FILE *f;

	if (!on) {
		if (start_up_dir_run >= 0)
			unlinkat(start_up_dir_run, "tenrin/start-up", 0);
		else
			unlink(START_UP_PATH);
		return;
	}
	if (start_up_dir_run >= 0) {
		mkdirat(start_up_dir_run, "tenrin", 0755);
		fd = openat(start_up_dir_run, "tenrin/start-up.new",
			    O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
	} else {
		mkdir_p("/run/tenrin");
		fd = open(START_UP_PATH ".new",
			  O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
	}
	if (fd < 0)
		return;
	/* The desktop's half of the cover runs as the person, and reads this. */
	fchmod(fd, 0644);
	f = fdopen(fd, "w");
	if (!f) {
		close(fd);
		return;
	}
	fprintf(f, "%" PRIu64 "\n", now_ms());
	if (fclose(f) != 0) {
		if (start_up_dir_run >= 0)
			unlinkat(start_up_dir_run, "tenrin/start-up.new", 0);
		else
			unlink(START_UP_PATH ".new");
		return;
	}
	if (start_up_dir_run >= 0) {
		if (renameat(start_up_dir_run, "tenrin/start-up.new",
			     start_up_dir_run, "tenrin/start-up") != 0)
			unlinkat(start_up_dir_run, "tenrin/start-up.new", 0);
	} else if (rename(START_UP_PATH ".new", START_UP_PATH) != 0) {
		unlink(START_UP_PATH ".new");
	}
}

/* A console for pictures between two others: shutting down, and between the
 * desktop and the sign-in screen. Nothing else uses it. */
#define BETWEEN_TTY "/dev/tty63"
#define BETWEEN_VT 63

/* The text console the picture stands in front of: the one on show, or for a
 * program without the right to that, its own. */
static const char *console = "/dev/tty0";

static int open_tty_console(void)
{
	if (start_up_dir_dev >= 0 && !strncmp(console, "/dev/", 5))
		return openat(start_up_dir_dev, console + 5, O_RDWR | O_CLOEXEC | O_NOCTTY);
	return open(console, O_RDWR | O_CLOEXEC | O_NOCTTY);
}

/* take: use the screen now. Without it the picture is only made ready behind a
 * desktop that still has the screen. */
static bool screen_open_as(struct screen *s, bool take)
{
	struct fb_var_screeninfo var;
	struct fb_fix_screeninfo fix;
	int tty;

	memset(s, 0, sizeof *s);
	s->fd = open_at_or(start_up_dir_dev, "fb0", "/dev/fb0", O_RDWR | O_CLOEXEC);
	if (s->fd < 0)
		return false;
	if (ioctl(s->fd, FBIOGET_VSCREENINFO, &var) < 0 ||
	    ioctl(s->fd, FBIOGET_FSCREENINFO, &fix) < 0)
		goto fail;
	if (var.bits_per_pixel != 32)
		goto fail;
	s->width = (int)var.xres;
	s->height = (int)var.yres;
	s->stride = (int)fix.line_length;
	/* With "quiet", the kernel leaves the screen off until the console first
	 * prints. Nothing has printed yet, so switch the screen on here: setting
	 * the mode it already has is skipped unless it is forced. */
	if (take) {
		var.activate = FB_ACTIVATE_NOW | FB_ACTIVATE_FORCE;
		if (ioctl(s->fd, FBIOPUT_VSCREENINFO, &var) < 0)
			goto fail;
		ioctl(s->fd, FBIOBLANK, FB_BLANK_UNBLANK);
	}

	s->draw = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, s->width, s->height);
	if (cairo_surface_status(s->draw) != CAIRO_STATUS_SUCCESS)
		goto fail;
	s->cr = cairo_create(s->draw);

	tty = take ? open_tty_console() : -1;
	if (tty >= 0) {
		ioctl(tty, KDSETMODE, KD_GRAPHICS);
		s->tty = tty;
	} else {
		s->tty = -1;
	}
	return true;
fail:
	if (s->draw)
		cairo_surface_destroy(s->draw);
	if (s->fd >= 0)
		close(s->fd);
	memset(s, 0, sizeof *s);
	s->fd = -1;
	return false;
}

static bool screen_open(struct screen *s)
{
	return screen_open_as(s, true);
}

/* Written, not mapped: every write tells the kernel to show it. Changes made
 * through a mapping did not all reach the screen. */
static void screen_blit_rows(struct screen *s, int from, int to)
{
	const unsigned char *src;
	int src_stride, y;
	size_t row = (size_t)s->width * 4u;

	if (from < 0)
		from = 0;
	if (to > s->height)
		to = s->height;
	cairo_surface_flush(s->draw);
	src = cairo_image_surface_get_data(s->draw);
	src_stride = cairo_image_surface_get_stride(s->draw);
	if (src_stride == s->stride) {
		size_t done = (size_t)s->stride * (size_t)from;
		size_t end = (size_t)s->stride * (size_t)to;
		while (done < end) {
			ssize_t n = pwrite(s->fd, src + done, end - done, (off_t)done);
			if (n <= 0)
				return;
			done += (size_t)n;
		}
		return;
	}
	for (y = from; y < to; y++)
		if (pwrite(s->fd, src + (size_t)y * (size_t)src_stride, row,
			   (off_t)y * s->stride) < 0)
			return;
}

static void screen_blit(struct screen *s)
{
	screen_blit_rows(s, 0, s->height);
}

/* keep: leave the picture up, for the next program to carry on from. */
static void screen_close(struct screen *s, bool keep)
{
	if (s->cr)
		cairo_destroy(s->cr);
	if (s->draw)
		cairo_surface_destroy(s->draw);
	if (s->tty >= 0) {
		if (!keep)
			ioctl(s->tty, KDSETMODE, KD_TEXT);
		close(s->tty);
	}
	if (s->fd >= 0)
		close(s->fd);
	s->cr = NULL;
	s->draw = NULL;
	s->tty = -1;
	s->fd = -1;
}

/* Early on, the kernel swaps its simple graphics driver for the real one. The
 * old screen then goes nowhere, so move to the new one. True if it moved. */
static bool screen_follow(struct screen *s)
{
	struct screen next;
	struct stat st;

	if (fstat(s->fd, &st) == 0 && st.st_nlink > 0)
		return false;
	if (!screen_open(&next))
		return false; /* not there yet: try again on the next pass */
	cairo_destroy(s->cr);
	cairo_surface_destroy(s->draw);
	if (s->tty >= 0)
		close(s->tty);
	close(s->fd);
	*s = next;
	return true;
}

/* --- pictures --- */

/* Kept larger than any screen needs, and made to fit once: shrinking a picture
 * takes long enough to be felt when typing. */
struct picture {
	cairo_surface_t *master;
	cairo_surface_t *fit; /* NULL until it is first drawn */
};

static struct picture load_png(const char *name)
{
	struct picture pic = { NULL, NULL };
	char path[256];

	snprintf(path, sizeof path, "%s/%s", ASSET_DIR, name);
	pic.master = cairo_image_surface_create_from_png(path);
	if (cairo_surface_status(pic.master) != CAIRO_STATUS_SUCCESS) {
		cairo_surface_destroy(pic.master);
		pic.master = NULL;
	}
	return pic;
}

static cairo_surface_t *picture_fit(struct picture *pic, int w, int h)
{
	cairo_t *cr;

	if (pic->fit && cairo_image_surface_get_width(pic->fit) == w &&
	    cairo_image_surface_get_height(pic->fit) == h)
		return pic->fit;
	if (pic->fit)
		cairo_surface_destroy(pic->fit);
	pic->fit = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, w, h);
	cr = cairo_create(pic->fit);
	cairo_scale(cr, (double)w / cairo_image_surface_get_width(pic->master),
		    (double)h / cairo_image_surface_get_height(pic->master));
	cairo_set_source_surface(cr, pic->master, 0, 0);
	cairo_pattern_set_filter(cairo_get_source(cr), CAIRO_FILTER_BEST);
	cairo_paint(cr);
	cairo_destroy(cr);
	return pic->fit;
}

static void paint_image(cairo_t *cr, struct picture *pic, double x, double y, int w,
			int h)
{
	cairo_set_source_surface(cr, picture_fit(pic, w, h), x, y);
	cairo_paint(cr);
}

/* --- sizes --- */

/* Sizes match the lock screen and the desktop: a screen with small dots gets
 * everything bigger. How big a screen is comes from its own report (EDID, 128
 * bytes), as the desktop's does. */
#define COLUMN 400

struct report {
	int dots_w, dots_h; /* its own best size */
	double mm; /* from corner to corner */
};

static bool report_read_fd(int fd, long at, struct report *r)
{
	static const unsigned char start[8] = { 0, 255, 255, 255, 255, 255, 255, 0 };
	unsigned char b[128];
	unsigned sum = 0;
	double shape;
	int i, mm_w, mm_h;
	ssize_t n;

	if (fd < 0)
		return false;
	n = pread(fd, b, sizeof b, at);
	close(fd);
	if (n != (ssize_t)sizeof b || memcmp(b, start, sizeof start))
		return false;
	for (i = 0; i < 128; i++)
		sum += b[i];
	if (sum % 256 || !(b[54] || b[55]))
		return false;
	r->dots_w = b[56] | (b[58] >> 4) << 8;
	r->dots_h = b[59] | (b[61] >> 4) << 8;
	mm_w = b[66] | (b[68] >> 4) << 8;
	mm_h = b[67] | (b[68] & 15) << 8;
	if (r->dots_w < 1 || r->dots_h < 1 || mm_w < 100 || mm_h < 60)
		return false;
	/* Some give a shape, such as 160 by 90, or nonsense. A real size has the
	 * same shape as the dots. */
	if ((mm_w == 160 && mm_h == 90) || (mm_w == 160 && mm_h == 100))
		return false;
	shape = ((double)mm_w / mm_h) / ((double)r->dots_w / r->dots_h);
	if (shape < 0.85 || shape > 1.18)
		return false;
	r->mm = hypot(mm_w, mm_h);
	return true;
}

__attribute__((unused))
static bool report_read(const char *path, long at, struct report *r)
{
	return report_read_fd(open(path, O_RDONLY | O_CLOEXEC), at, r);
}

/* From corner to corner in millimetres, or 0 if no screen says. The report the
 * start-up menu handed to the kernel comes first: it is there before the real
 * graphics driver is, and it never changes, so neither do the sizes. */
static double screen_mm(int width, int height)
{
	struct report r;
	double other = 0;
	char path[300];
	struct dirent *e;
	DIR *dir;
	int i;

	for (i = 0; i < 2; i++) {
		if (i == 0) {
			int fd = open_at_or(start_up_dir_sys, "kernel/boot_params/data",
					    "/sys/kernel/boot_params/data",
					    O_RDONLY | O_CLOEXEC);
			if (!report_read_fd(fd, 0x140, &r))
				continue;
			if ((r.dots_w == width && r.dots_h == height) ||
			    (r.dots_w == height && r.dots_h == width))
				return r.mm;
			other = r.mm;
			continue;
		}
		dir = opendir_at_or(start_up_dir_sys, "class/drm", "/sys/class/drm");
		while (dir && (e = readdir(dir))) {
			int fd;

			if (e->d_name[0] == '.')
				continue;
			if (start_up_dir_sys >= 0) {
				snprintf(path, sizeof path, "class/drm/%s/edid", e->d_name);
				fd = openat(start_up_dir_sys, path, O_RDONLY | O_CLOEXEC);
			} else {
				snprintf(path, sizeof path, "/sys/class/drm/%s/edid", e->d_name);
				fd = open(path, O_RDONLY | O_CLOEXEC);
			}
			if (!report_read_fd(fd, 0, &r))
				continue;
			if ((r.dots_w == width && r.dots_h == height) ||
			    (r.dots_w == height && r.dots_h == width)) {
				closedir(dir);
				return r.mm;
			}
			if (other <= 0)
				other = r.mm;
		}
		if (dir)
			closedir(dir);
	}
	return other;
}

/* mm: the screen's size, or 0 if it isn't known. Then a size suits a screen
 * 1080 dots high, and grows with a taller one. */
static double scale_for(int width, int height, double mm)
{
	double scale, an_inch = mm > 0 ? hypot(width, height) / (mm / 25.4) : 0;

	/* The desktop changes size at the same two places. This grows less than it
	 * does: there is only a name and a box to see. tenrin-lock does the same. */
	if (an_inch > 200)
		scale = 1.5;
	else if (an_inch > 140)
		scale = 1.2;
	else if (an_inch > 0)
		scale = 1;
	else
		scale = fmax(height / 1080.0, 1);
	/* Whatever the screen says, it all has to fit. */
	if (scale > 1)
		scale = fmax(fmin(scale, height / 480.0), 1);
	if (COLUMN * scale > width - 48)
		scale = (width - 48) / (double)COLUMN;
	return scale;
}

/* Asked for with every picture, so the answer is kept. */
static int known_w, known_h;
static double known;

static double screen_scale(int width, int height)
{
	if (width != known_w || height != known_h) {
		known = scale_for(width, height, screen_mm(width, height));
		known_w = width;
		known_h = height;
	}
	return known;
}

/* The name and the box are in the middle of the screen together, and the name
 * stays where it is from the first picture to the last.
 * What changes is under it: nothing, then the password box, then nothing. */
struct places {
	double scale;
	int x, w; /* of the name and the box alike */
	int name_y, name_h;
	int box_y, box_h;
};

static struct places places_on(int width, int height)
{
	struct places p;
	double s = p.scale = screen_scale(width, height);

	p.w = (int)round(COLUMN * s);
	p.x = (width - p.w) / 2;
	p.name_h = (int)round(p.w * 141.5 / 552.75); /* the shape of tenrin-name-tagline-orange.svg */
	p.box_h = (int)round(56 * s);
	p.name_y = (height - p.name_h - (int)round(40 * s) - p.box_h) / 2;
	p.box_y = p.name_y + p.name_h + (int)round(40 * s);
	return p;
}

/* --- starting up --- */

static void draw_name(cairo_t *cr, int width, int height, struct picture *name)
{
	struct places p = places_on(width, height);

	set_source(cr, COL_FIELD);
	cairo_paint(cr);
	paint_image(cr, name, p.x, p.name_y, p.w, p.name_h);
}

/* The name alone. No bar: nothing reports how far a start-up has got, and one
 * that only guesses looks stuck. */
static void show_cover(struct screen *s, struct picture *name)
{
	draw_name(s->cr, s->width, s->height, name);
	screen_blit(s);
}

/* --- shutting down --- */

/* The emblem is 160 across. Its picture has a clear edge of 8 all round. */
#define EMBLEM 176

/* The password screen has no use for it. */
__attribute__((unused))
static void draw_emblem(cairo_t *cr, int width, int height, struct picture *emblem)
{
	int size = (int)round(EMBLEM * screen_scale(width, height));

	set_source(cr, COL_FIELD);
	cairo_paint(cr);
	paint_image(cr, emblem, (width - size) / 2, (height - size) / 2, size, size);
}

#endif
