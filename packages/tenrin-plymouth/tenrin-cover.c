/* Tenrin's desktop start-up fade, between-screens cover, and shutdown screen.
 *
 *   tenrin-cover desktop   shows the still name and tagline above Hyprland
 *                          until its bar and wallpaper are drawn, then fades
 *                          smoothly into the desktop (instant with Reduce
 *                          motion). Plain black if Hyprland couldn't adopt
 *                          the start-up picture
 *
 *   tenrin-cover leave poweroff | reboot | firmware
 *                          fades the desktop out, then asks systemd to shut
 *                          down or restart; if that is refused, the desktop
 *                          comes back at once. If the start-up files don't match
 *                          the system (`tenrin start-up`), it asks first, with
 *                          tenrin-leave-stopped; "anyway" after it skips that
 *   tenrin-cover leaving poweroff | reboot
 *                          takes the screen over from the desktop with the
 *                          same picture, before the desktop is told to end
 *                          (tenrin-leave@.service, tenrin-leave-hold)
 *
 *   tenrin-cover leave signout
 *                          fades the desktop into the name, then ends it
 *   tenrin-cover between signout | signin
 *                          keeps the still name up between the desktop and the
 *                          sign-in screen, and back (tenrin-between@.service)
 *   tenrin-cover front     from that name to the desktop's own console, before
 *                          it starts (tenrin-start-desktop)
 *
 * It is only a picture. Starting up never waits for it, and goes on without it
 * if it fails; shutting down waits at most LEAVE_WAIT_MS for the fade. After 40
 * seconds (50 over the desktop, 15 when shutting down) it goes, whatever has
 * happened.
 */

#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <linux/vt.h>
#include <poll.h>
#include <pwd.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/sysmacros.h>
#include <sys/wait.h>
#include <wayland-client.h>

#include "start-up.h"
#include "viewporter.h"
#include "wlr-layer-shell.h"

/* Crisp, polished fade into the desktop and out into shutdown. */
#define FADE_MS 300
/* How long the between-signin console picture stays fresh once a desktop takes over. */
#define HANDOVER_MS 1000
/* The shutdown screen never hides a shutdown that is stuck for longer. */
#define LEAVE_LIMIT_MS 15000
/* How long shutting down waits for the desktop to fade, at most. */
#define LEAVE_WAIT_MS 1500
/* How long the desktop is kept from ending while the screen is taken over. */
#define TAKE_LIMIT_MS 1500

static volatile sig_atomic_t stop;

/* "Shutting down" or "Restarting", said only if it takes too long; NULL while
 * starting. */
static const char *leaving;

static void on_signal(int sig)
{
	(void)sig;
	stop = 1;
}

/* Milliseconds since the cover went up, or COVER_LIMIT_MS if none is up. */
static uint64_t cover_elapsed(void)
{
	FILE *f = fopen(START_UP_PATH, "re");
	uint64_t since, now = now_ms();
	bool ok;

	if (!f)
		return COVER_LIMIT_MS;
	ok = fscanf(f, "%" SCNu64, &since) == 1 && since <= now;
	fclose(f);
	return ok ? now - since : COVER_LIMIT_MS;
}

/* --- on the text console --- */

/* The number of the console on show, or 0 if it can't be told. */
static int console_on_show(int tty)
{
	struct vt_stat st;

	return ioctl(tty, VT_GETSTATE, &st) == 0 ? st.v_active : 0;
}

/* The kernel ignores a switch away from a console showing a picture, unless a
 * program answers for it. These are the ones answered for, -1 when not. */
static int own_console = -1, first_console = -1;

static void on_switch_away(int sig)
{
	int kept = errno;

	(void)sig;
	if (own_console >= 0)
		ioctl(own_console, VT_RELDISP, 1);
	if (first_console >= 0)
		ioctl(first_console, VT_RELDISP, 1);
	errno = kept;
}

static bool answer_for(int tty, bool yes)
{
	struct vt_mode mode = { .mode = yes ? VT_PROCESS : VT_AUTO };

	if (yes) {
		mode.relsig = SIGUSR1;
		mode.acqsig = SIGUSR2;
	}
	return ioctl(tty, VT_SETMODE, &mode) == 0;
}

/* The kernel may switch from our own console by itself again. */
static void let_go_of_own_console(void)
{
	if (own_console < 0)
		return;
	answer_for(own_console, false);
	close(own_console);
	own_console = -1;
}

/* A desktop has the screen once it handles switching consoles itself. From then
 * on this program must not touch the console at all. */
static bool desktop_has_screen(int tty)
{
	struct vt_mode mode;

	/* Our own console between the desktop and signing in does that too. */
	return console_on_show(tty) != BETWEEN_VT &&
	       ioctl(tty, VT_GETMODE, &mode) == 0 && mode.mode == VT_PROCESS;
}

/* Another disk's password, say: its text prompt must not be hidden. */
static bool being_asked(void)
{
	DIR *dir = opendir("/run/systemd/ask-password");
	struct dirent *entry;
	bool found = false;

	if (!dir)
		return false;
	while (!found && (entry = readdir(dir)))
		found = !strncmp(entry->d_name, "ask.", 4);
	closedir(dir);
	return found;
}

static int open_console(void)
{
	return open("/dev/tty0", O_RDWR | O_CLOEXEC | O_NOCTTY);
}

/* Gives the text back, unless a desktop has the screen. */
static int release(void)
{
	int tty = open_console();

	if (tty < 0)
		return 0;
	if (!desktop_has_screen(tty)) {
		bool between = console_on_show(tty) == BETWEEN_VT;

		unlink(START_UP_PATH);
		let_go_of_own_console();
		ioctl(tty, KDSETMODE, KD_TEXT);
		if (between)
			ioctl(tty, VT_ACTIVATE, 1);
	}
	close(tty);
	return 0;
}

/* Whether a settings file has Reduce motion on. */
static bool motion_reduced_in(const char *path)
{
	int fd = open(path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
	struct stat st;
	char line[128];
	bool on = false;
	FILE *f;

	if (fd < 0)
		return false;
	if (fstat(fd, &st) < 0 || !S_ISREG(st.st_mode) || !(f = fdopen(fd, "r"))) {
		close(fd);
		return false;
	}
	while (fgets(line, sizeof line, f))
		if (!strncmp(line, "reduce_motion=", 14))
			on = !strncmp(line + 14, "yes", 3);
	fclose(f);
	return on;
}

/* Keeps the still name and tagline up between the sign-in screen and the
 * desktop, until the desktop takes the screen. */
static int cover_between_signin(struct picture *name)
{
	struct screen screen;
	bool opened = false;
	uint64_t taken_at = 0;

	while (!stop) {
		uint64_t t = cover_elapsed();
		int tty = open_console(), mode = KD_TEXT;
		bool whole = false;

		if (tty < 0)
			return 1;
		if (desktop_has_screen(tty)) {
			close(tty);
			if (!opened)
				return 0;
			if (t >= COVER_LIMIT_MS) {
				set_source(screen.cr, COL_FIELD);
				cairo_paint(screen.cr);
				screen_blit(&screen);
				break;
			}
			if (!taken_at)
				taken_at = now_ms();
			if (now_ms() - taken_at < HANDOVER_MS) {
				show_cover(&screen, name);
				poll(NULL, 0, 50);
			} else {
				break;
			}
			continue;
		}
		taken_at = 0;
		if (t >= COVER_LIMIT_MS || being_asked()) {
			close(tty);
			break;
		}
		if (ioctl(tty, KDGETMODE, &mode) == 0 && mode != KD_GRAPHICS) {
			ioctl(tty, KDSETMODE, KD_GRAPHICS);
			whole = true;
		}
		close(tty);
		if (!opened)
			whole = opened = screen_open(&screen);
		else if (screen_follow(&screen))
			whole = true;
		if (opened && whole)
			show_cover(&screen, name);
		poll(NULL, 0, 50);
	}
	if (opened)
		screen_close(&screen, true);
	return release();
}

/* A desktop that ends while it has the screen switches the display off, and the
 * console it was on goes back to text: two black blinks. So move to a console of
 * our own while the desktop is still running. It then lets go of the screen and
 * leaves the display on. Omarchy's way (its shutdown-handoff), without Plymouth. */
static void leave_for_own_console(bool answer)
{
	int tty = open(BETWEEN_TTY, O_RDWR | O_CLOEXEC | O_NOCTTY);

	if (tty < 0)
		return; /* wait for the desktop to end, blinks and all */
	if (ioctl(tty, KDSETMODE, KD_GRAPHICS) == 0) {
		if (answer && answer_for(tty, true))
			own_console = tty;
		ioctl(tty, VT_ACTIVATE, BETWEEN_VT);
	}
	if (own_console != tty)
		close(tty);
}

/* From the sign-in screen to our own console, so that what happens on the first
 * one as the sign-in ends and the desktop starts isn't seen. Waits for it, half
 * a second at most: without it there is a moment of black. */
static void leave_signin_for_own_console(void)
{
	struct vt_mode mode;
	int i;

	first_console = open_console();
	if (first_console < 0)
		return;
	if (console_on_show(first_console) == BETWEEN_VT ||
	    ioctl(first_console, VT_GETMODE, &mode) < 0 || mode.mode != VT_AUTO ||
	    !answer_for(first_console, true)) {
		close(first_console);
		first_console = -1;
		return;
	}
	leave_for_own_console(true);
	for (i = 0; i < 100 && console_on_show(first_console) != BETWEEN_VT; i++)
		poll(NULL, 0, 5);
	answer_for(first_console, false);
	close(first_console);
	first_console = -1;
}

/* For tenrin-start-desktop: brings the desktop's own console to the front, still
 * hidden, from behind the name. Does nothing if the name isn't on its own one. */
static int come_to_front(void)
{
	unsigned int dev = 0;
	int tty = open("/dev/tty", O_RDWR | O_CLOEXEC | O_NOCTTY), ours, i;

	if (tty < 0)
		return 1;
	if (console_on_show(tty) == BETWEEN_VT && ioctl(tty, TIOCGDEV, &dev) == 0 &&
	    major(dev) == 4 && minor(dev) < BETWEEN_VT) {
		ours = (int)minor(dev);
		ioctl(tty, KDSETMODE, KD_GRAPHICS);
		ioctl(tty, VT_ACTIVATE, ours);
		for (i = 0; i < 200 && console_on_show(tty) != ours; i++)
			poll(NULL, 0, 5);
	}
	close(tty);
	return 0;
}

typedef void draw_fn(cairo_t *cr, int width, int height, struct picture *picture);

/* signing_out: not shutting down, but on the way to the sign-in screen, which
 * draws over this picture and then moves to its own console. */
static int leave_console(struct picture *emblem, draw_fn *draw, bool signing_out)
{
	uint64_t since = now_ms();
	struct screen screen;
	bool opened = false, taken = false, told = false;

	/* In the console's own memory before anything can show it. */
	if (screen_open_as(&screen, false)) {
		opened = true;
		draw(screen.cr, screen.width, screen.height, emblem);
		screen_blit(&screen);
	}
	leave_for_own_console(signing_out);
	while (!stop) {
		int tty = open_console(), mode = KD_TEXT;
		bool desktop, whole = false;

		if (tty < 0)
			return 0;
		if (signing_out && taken && console_on_show(tty) != BETWEEN_VT) {
			close(tty);
			let_go_of_own_console();
			return 0;
		}
		if (signing_out && now_ms() - since >= LEAVE_LIMIT_MS) {
			let_go_of_own_console();
			ioctl(tty, KDSETMODE, KD_TEXT);
			ioctl(tty, VT_ACTIVATE, 1);
			close(tty);
			return 1;
		}
		if (now_ms() - since >= LEAVE_LIMIT_MS) {
			desktop = desktop_has_screen(tty);
			if (opened) {
				set_source(screen.cr, COL_FIELD);
				cairo_paint(screen.cr);
				screen_blit(&screen);
				screen_close(&screen, true);
			}
			release();
			if (!desktop)
				dprintf(tty, "\033[H\033[J%s is taking longer than usual.\r\n",
					leaving);
			close(tty);
			return 0;
		}
		desktop = desktop_has_screen(tty);
		if (!desktop && ioctl(tty, KDGETMODE, &mode) == 0 && mode != KD_GRAPHICS) {
			ioctl(tty, KDSETMODE, KD_GRAPHICS);
			whole = true;
		}
		close(tty);

		if (!desktop && !taken) {
			struct screen next;

			if (screen_open(&next)) {
				if (opened)
					screen_close(&screen, true);
				screen = next;
				opened = taken = whole = true;
			}
		} else if (!opened) {
			whole = opened = screen_open_as(&screen, false);
		}
		if (opened && whole) {
			draw(screen.cr, screen.width, screen.height, emblem);
			screen_blit(&screen);
		}
		if (!told && (taken || now_ms() - since >= TAKE_LIMIT_MS)) {
			ready();
			told = true;
		}
		poll(NULL, 0, 10);
	}
	return 0;
}

/* --- on the desktop --- */

struct buffer {
	struct wl_buffer *wl;
	cairo_surface_t *image;
	void *data;
	size_t size;
	bool busy;
};

struct display {
	struct wl_output *output;
	int32_t mode_w, mode_h, transform;
	struct wl_surface *surface;
	struct zwlr_layer_surface_v1 *layer;
	struct wp_viewport *viewport;
	struct buffer buffers[2];
	cairo_surface_t *picture; /* the cover, at full strength */
	int32_t width, height;    /* in the display's own dots */
	uint32_t logical_w, logical_h;
	bool sized;
	bool pictured; /* the cover picture is drawn once */
	bool covered;  /* its cover is up at full strength */
	bool waiting;  /* for the display to show the last fade frame */
	struct display *next;
};

static struct wl_compositor *compositor;
static struct wl_shm *shm;
static struct wl_seat *seat;
static struct zwlr_layer_shell_v1 *layer_shell;
static struct wp_viewporter *viewporter;
static struct display *displays;

static void output_geometry(void *data, struct wl_output *output, int32_t x, int32_t y,
			    int32_t w, int32_t h, int32_t subpixel, const char *make,
			    const char *model, int32_t transform)
{
	struct display *d = data;

	(void)output, (void)x, (void)y, (void)w, (void)h;
	(void)subpixel, (void)make, (void)model;
	d->transform = transform;
}

static void output_mode(void *data, struct wl_output *output, uint32_t flags, int32_t w,
			int32_t h, int32_t refresh)
{
	struct display *d = data;

	(void)output, (void)refresh;
	if (flags & WL_OUTPUT_MODE_CURRENT) {
		d->mode_w = w;
		d->mode_h = h;
	}
}

static void output_done(void *data, struct wl_output *output)
{
	(void)data, (void)output;
}

static void output_scale(void *data, struct wl_output *output, int32_t factor)
{
	(void)data, (void)output, (void)factor;
}

static void output_words(void *data, struct wl_output *output, const char *words)
{
	(void)data, (void)output, (void)words;
}

static const struct wl_output_listener output_events = {
	.geometry = output_geometry,
	.mode = output_mode,
	.done = output_done,
	.scale = output_scale,
	.name = output_words,
	.description = output_words,
};

/* The pointer is hidden over these screens, and clicks nothing under them. */
static void pointer_enter(void *data, struct wl_pointer *pointer, uint32_t serial,
			  struct wl_surface *surface, wl_fixed_t x, wl_fixed_t y)
{
	(void)data, (void)surface, (void)x, (void)y;
	wl_pointer_set_cursor(pointer, serial, NULL, 0, 0);
}

static void pointer_leave(void *data, struct wl_pointer *pointer, uint32_t serial,
			  struct wl_surface *surface)
{
	(void)data, (void)pointer, (void)serial, (void)surface;
}

static void pointer_motion(void *data, struct wl_pointer *pointer, uint32_t time,
			   wl_fixed_t x, wl_fixed_t y)
{
	(void)data, (void)pointer, (void)time, (void)x, (void)y;
}

static void pointer_button(void *data, struct wl_pointer *pointer, uint32_t serial,
			   uint32_t time, uint32_t button, uint32_t state)
{
	(void)data, (void)pointer, (void)serial, (void)time, (void)button, (void)state;
}

static void pointer_axis(void *data, struct wl_pointer *pointer, uint32_t time,
			 uint32_t axis, wl_fixed_t value)
{
	(void)data, (void)pointer, (void)time, (void)axis, (void)value;
}

static const struct wl_pointer_listener pointer_events = {
	.enter = pointer_enter,
	.leave = pointer_leave,
	.motion = pointer_motion,
	.button = pointer_button,
	.axis = pointer_axis,
};

static void seat_capabilities(void *data, struct wl_seat *wl_seat, uint32_t caps)
{
	static struct wl_pointer *pointer;

	(void)data;
	if (!pointer && (caps & WL_SEAT_CAPABILITY_POINTER)) {
		pointer = wl_seat_get_pointer(wl_seat);
		wl_pointer_add_listener(pointer, &pointer_events, NULL);
	}
}

static const struct wl_seat_listener seat_events = { .capabilities = seat_capabilities };

static void on_global(void *data, struct wl_registry *registry, uint32_t name,
		      const char *interface, uint32_t version)
{
	(void)data;
	if (!strcmp(interface, wl_compositor_interface.name) && version >= 4) {
		compositor = wl_registry_bind(registry, name, &wl_compositor_interface, 4);
	} else if (!strcmp(interface, wl_shm_interface.name)) {
		shm = wl_registry_bind(registry, name, &wl_shm_interface, 1);
	} else if (!strcmp(interface, wl_seat_interface.name) && !seat) {
		seat = wl_registry_bind(registry, name, &wl_seat_interface, 1);
		wl_seat_add_listener(seat, &seat_events, NULL);
	} else if (!strcmp(interface, zwlr_layer_shell_v1_interface.name)) {
		layer_shell = wl_registry_bind(registry, name,
					       &zwlr_layer_shell_v1_interface, 1);
	} else if (!strcmp(interface, wp_viewporter_interface.name)) {
		viewporter = wl_registry_bind(registry, name, &wp_viewporter_interface, 1);
	} else if (!strcmp(interface, wl_output_interface.name)) {
		struct display *d = calloc(1, sizeof *d);

		if (!d)
			return;
		d->output = wl_registry_bind(registry, name, &wl_output_interface, 1);
		wl_output_add_listener(d->output, &output_events, d);
		d->next = displays;
		displays = d;
	}
}

static void on_global_remove(void *data, struct wl_registry *registry, uint32_t name)
{
	(void)data, (void)registry, (void)name;
}

static const struct wl_registry_listener registry_events = {
	.global = on_global,
	.global_remove = on_global_remove,
};

static void buffer_release(void *data, struct wl_buffer *wl)
{
	struct buffer *b = data;

	(void)wl;
	b->busy = false;
}

static const struct wl_buffer_listener buffer_events = { .release = buffer_release };

static bool buffer_make(struct buffer *b, int32_t width, int32_t height)
{
	int stride = cairo_format_stride_for_width(CAIRO_FORMAT_ARGB32, width);
	struct wl_shm_pool *pool;
	int fd;

	b->size = (size_t)stride * (size_t)height;
	fd = memfd_create("tenrin-cover", MFD_CLOEXEC);
	if (fd < 0)
		return false;
	if (ftruncate(fd, (off_t)b->size) < 0) {
		close(fd);
		return false;
	}
	b->data = mmap(NULL, b->size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
	if (b->data == MAP_FAILED) {
		close(fd);
		return false;
	}
	pool = wl_shm_create_pool(shm, fd, (int32_t)b->size);
	b->wl = wl_shm_pool_create_buffer(pool, 0, width, height, stride,
					  WL_SHM_FORMAT_ARGB8888);
	wl_shm_pool_destroy(pool);
	close(fd);
	wl_buffer_add_listener(b->wl, &buffer_events, b);
	b->image = cairo_image_surface_create_for_data(b->data, CAIRO_FORMAT_ARGB32,
						       width, height, stride);
	return cairo_surface_status(b->image) == CAIRO_STATUS_SUCCESS;
}

static void layer_configure(void *data, struct zwlr_layer_surface_v1 *layer,
			    uint32_t serial, uint32_t w, uint32_t h)
{
	struct display *d = data;

	zwlr_layer_surface_v1_ack_configure(layer, serial);
	d->logical_w = w;
	d->logical_h = h;
	if (d->viewport && w && h)
		wp_viewport_set_destination(d->viewport, (int32_t)w, (int32_t)h);
	if (d->sized || !w || !h)
		return;
	/* One dot of the picture to one dot of the display, however the desktop is
	 * scaled, so it matches the start-up picture exactly. */
	d->width = (int32_t)w;
	d->height = (int32_t)h;
	if (d->viewport && d->mode_w > 0 && d->mode_h > 0) {
		bool turned = d->transform & 1;
		d->width = turned ? d->mode_h : d->mode_w;
		d->height = turned ? d->mode_w : d->mode_h;
	}
	d->picture = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, d->width, d->height);
	d->sized = cairo_surface_status(d->picture) == CAIRO_STATUS_SUCCESS &&
		   buffer_make(&d->buffers[0], d->width, d->height) &&
		   buffer_make(&d->buffers[1], d->width, d->height);
	if (!d->sized)
		stop = 1;
}

static void layer_closed(void *data, struct zwlr_layer_surface_v1 *layer)
{
	(void)data, (void)layer;
	stop = 1;
}

static const struct zwlr_layer_surface_v1_listener layer_events = {
	.configure = layer_configure,
	.closed = layer_closed,
};

static void display_open(struct display *d)
{
	d->surface = wl_compositor_create_surface(compositor);
	if (viewporter)
		d->viewport = wp_viewporter_get_viewport(viewporter, d->surface);
	d->layer = zwlr_layer_shell_v1_get_layer_surface(
		layer_shell, d->surface, d->output, ZWLR_LAYER_SHELL_V1_LAYER_OVERLAY,
		"tenrin.cover");
	zwlr_layer_surface_v1_set_anchor(d->layer,
					 ZWLR_LAYER_SURFACE_V1_ANCHOR_TOP |
						 ZWLR_LAYER_SURFACE_V1_ANCHOR_BOTTOM |
						 ZWLR_LAYER_SURFACE_V1_ANCHOR_LEFT |
						 ZWLR_LAYER_SURFACE_V1_ANCHOR_RIGHT);
	zwlr_layer_surface_v1_set_exclusive_zone(d->layer, -1);
	if (leaving)
		zwlr_layer_surface_v1_set_keyboard_interactivity(d->layer, 1);
	zwlr_layer_surface_v1_add_listener(d->layer, &layer_events, d);
	wl_surface_commit(d->surface);
}

static void frame_done(void *data, struct wl_callback *callback, uint32_t time)
{
	struct display *d = data;

	(void)time;
	wl_callback_destroy(callback);
	d->waiting = false;
}

static const struct wl_callback_listener frame_events = { .done = frame_done };

/* The shutdown screen, fading smoothly in to full strength. */
static void display_leave(struct display *d, double strength)
{
	struct buffer *b = !d->buffers[0].busy ? &d->buffers[0] : &d->buffers[1];
	cairo_t *cr;

	if (!d->sized || b->busy || d->covered || (d->waiting && strength < 1))
		return;
	cr = cairo_create(b->image);
	cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
	cairo_paint(cr);
	cairo_set_operator(cr, CAIRO_OPERATOR_OVER);
	cairo_set_source_surface(cr, d->picture, 0, 0);
	cairo_paint_with_alpha(cr, strength);
	cairo_destroy(cr);
	cairo_surface_flush(b->image);
	b->busy = true;
	if (strength < 1) {
		d->waiting = true;
		wl_callback_add_listener(wl_surface_frame(d->surface), &frame_events, d);
	}
	wl_surface_attach(d->surface, b->wl, 0, 0);
	wl_surface_damage_buffer(d->surface, 0, 0, d->width, d->height);
	wl_surface_commit(d->surface);
	d->covered = strength >= 1;
}

/* The still start-up cover above the desktop: drawn once opaque so Hyprland
 * releases startup_hold_layer immediately, then faded smoothly out. */
static void display_draw(struct display *d, double strength)
{
	struct buffer *b = !d->buffers[0].busy ? &d->buffers[0] : &d->buffers[1];
	cairo_t *cr;

	if (!d->sized || b->busy || (d->covered && strength >= 1))
		return;
	if (strength < 1 && d->waiting)
		return;
	cr = cairo_create(b->image);
	cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
	cairo_paint(cr);
	cairo_set_operator(cr, CAIRO_OPERATOR_OVER);
	cairo_set_source_surface(cr, d->picture, 0, 0);
	cairo_paint_with_alpha(cr, strength);
	cairo_destroy(cr);
	cairo_surface_flush(b->image);
	b->busy = true;
	if (strength < 1) {
		d->waiting = true;
		wl_callback_add_listener(wl_surface_frame(d->surface), &frame_events, d);
	}
	wl_surface_attach(d->surface, b->wl, 0, 0);
	wl_surface_damage_buffer(d->surface, 0, 0, d->width, d->height);
	wl_surface_commit(d->surface);
	d->covered = strength >= 1;
}

static bool in_session(const char *name)
{
	const char *dir = getenv("XDG_RUNTIME_DIR");
	char path[512];

	if (!dir || (size_t)snprintf(path, sizeof path, "%s/%s", dir, name) >= sizeof path)
		return false;
	return access(path, F_OK) == 0;
}

/* Once for each sign-in, so starting the desktop's programs again never brings
 * the cover back. */
static bool first_time(void)
{
	const char *dir = getenv("XDG_RUNTIME_DIR");
	char path[512];
	int fd;

	if (!dir || (size_t)snprintf(path, sizeof path, "%s/tenrin-cover-shown", dir) >=
			    sizeof path)
		return false;
	fd = open(path, O_CREAT | O_EXCL | O_WRONLY | O_CLOEXEC, 0600);
	if (fd < 0)
		return false;
	close(fd);
	return true;
}

static bool reduce_motion(void)
{
	const char *state = getenv("XDG_STATE_HOME"), *home = getenv("HOME");
	char path[512];
	int n;

	if (state && state[0])
		n = snprintf(path, sizeof path, "%s/tenrin/appearance", state);
	else
		n = snprintf(path, sizeof path, "%s/.local/state/tenrin/appearance",
			     home ? home : "");
	return n > 0 && (size_t)n < sizeof path && motion_reduced_in(path);
}

/* Finds the displays and puts an empty layer above each. */
static struct wl_display *desktop_open(void)
{
	struct wl_display *wl = wl_display_connect(NULL);
	struct wl_registry *registry;
	struct display *d;

	if (!wl)
		return NULL;
	registry = wl_display_get_registry(wl);
	wl_registry_add_listener(registry, &registry_events, NULL);
	if (wl_display_roundtrip(wl) < 0 || wl_display_roundtrip(wl) < 0)
		return NULL;
	if (!compositor || !shm || !layer_shell || !displays)
		return NULL;
	for (d = displays; d; d = d->next)
		display_open(d);
	return wl;
}

/* Sends what was drawn and hears back, waiting up to a frame. False once the
 * desktop has gone. */
static bool desktop_step(struct wl_display *wl)
{
	struct pollfd fd = { .fd = wl_display_get_fd(wl), .events = POLLIN };

	while (wl_display_prepare_read(wl) != 0)
		if (wl_display_dispatch_pending(wl) < 0)
			return false;
	wl_display_flush(wl);
	if (poll(&fd, 1, 16) > 0)
		wl_display_read_events(wl);
	else
		wl_display_cancel_read(wl);
	return wl_display_dispatch_pending(wl) >= 0;
}

/* Tell tenrin-unlock that Hyprland has our opaque cover on screen, so it can
 * close its held non-master DRM fd and exit cleanly. */
static void notify_splash_done(void)
{
	struct sockaddr_un addr;
	int fd;

	fd = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
	if (fd < 0)
		return;
	memset(&addr, 0, sizeof addr);
	addr.sun_family = AF_UNIX;
	snprintf(addr.sun_path, sizeof addr.sun_path, "%s", SPLASH_SOCK);
	if (connect(fd, (struct sockaddr *)&addr, sizeof addr) == 0) {
		if (write(fd, "done\n", 5) < 0) {
		}
	}
	close(fd);
}

static int cover_desktop(void)
{
	/* Set by tenrin-start-desktop: Hyprland keeps the start-up picture up
	 * until this one is over it, so the still name and tagline carry on
	 * seamlessly, then fade into the desktop. Without that the screen has
	 * gone black, so only black fades. */
	const char *kept = getenv("AQ_SPLASH_ADOPT");
	struct picture name = { NULL, NULL };
	uint64_t ready_at = 0;
	bool still = reduce_motion(), notified = false;
	struct wl_display *wl;
	struct display *d;

	if (!first_time())
		return 0;
	if (kept && !strcmp(kept, "1"))
		name = load_png("name.png");
	wl = desktop_open();
	if (!wl)
		return 1;

	while (!stop) {
		uint64_t t = cover_elapsed(), now = now_ms();
		double strength = 1;
		bool all_up = true;

		for (d = displays; d; d = d->next) {
			if (d->sized && !d->pictured) {
				cairo_t *cr = cairo_create(d->picture);

				set_source(cr, COL_FIELD);
				cairo_paint(cr);
				if (name.master)
					draw_name(cr, d->width, d->height, &name);
				cairo_destroy(cr);
				d->pictured = true;
			}
		}
		if (!ready_at && (t >= DESKTOP_LIMIT_MS || (in_session("tenrin-bar-ready") &&
							    in_session("tenrin-wallpaper-ready")))) {
			if (still)
				break;
			ready_at = now;
		}
		if (ready_at) {
			double gone = (double)(now - ready_at) / FADE_MS;

			if (gone >= 1)
				break;
			strength = 1 - smooth(gone);
		}
		for (d = displays; d; d = d->next) {
			display_draw(d, strength);
			all_up = all_up && d->covered;
		}
		if (all_up && !notified) {
			wl_display_roundtrip(wl);
			notify_splash_done();
			notified = true;
		}
		if (!desktop_step(wl))
			return 1;
	}
	if (!notified)
		notify_splash_done();
	wl_display_disconnect(wl);
	return 0;
}

/* --- leaving the desktop --- */

/* Fades the desktop out, says so down the pipe, and stays up until the desktop
 * itself ends. */
static int leave_desktop(int told, bool signing_out)
{
	struct picture emblem = load_png(signing_out ? "name.png" : "emblem.png");
	draw_fn *paint = signing_out ? draw_name : draw_emblem;
	uint64_t since = now_ms(), shown_at = 0;
	struct wl_display *wl;
	struct display *d;
	bool still = reduce_motion(), said = false;

	if (!emblem.master)
		return 1;
	wl = desktop_open();
	if (!wl)
		return 1;

	while (!stop && now_ms() - since < LEAVE_LIMIT_MS) {
		bool sized = true, covered = true;
		double strength = 0;

		for (d = displays; d; d = d->next)
			sized = sized && d->sized;
		if (sized && !shown_at) {
			for (d = displays; d; d = d->next) {
				cairo_t *cr = cairo_create(d->picture);

				paint(cr, d->width, d->height, &emblem);
				cairo_destroy(cr);
			}
			shown_at = now_ms();
		}
		if (shown_at) {
			double gone = (double)(now_ms() - shown_at) / FADE_MS;

			strength = still || gone >= 1 ? 1 : smooth(gone);
		}
		for (d = displays; d; d = d->next) {
			if (shown_at)
				display_leave(d, strength);
			covered = covered && d->covered;
		}
		if (!desktop_step(wl))
			return 0;
		if (covered && !said) {
			if (wl_display_roundtrip(wl) < 0 || write(told, "", 1) != 1)
				return 1;
			said = true;
		}
	}
	return 0;
}

static int run(char *const command[])
{
	int status;
	pid_t pid = fork();

	if (pid == 0) {
		execvp(command[0], command);
		_exit(127);
	}
	if (pid < 0)
		return 1;
	while (waitpid(pid, &status, 0) < 0)
		if (errno != EINTR)
			return 1;
	return WIFEXITED(status) ? WEXITSTATUS(status) : 1;
}

/* The picture is another process, so shutting down works without it. */
static int leave(const char *how)
{
	bool off = !strcmp(how, "poweroff"), signing_out = !strcmp(how, "signout");
	char *quiet[] = { "systemctl", "--no-ask-password", off ? "poweroff" : "reboot",
			  !strcmp(how, "firmware") ? "--firmware-setup" : NULL, NULL };
	char *between[] = { "systemctl", "--no-ask-password", "start",
			    "tenrin-between@signout.service", NULL };
	char *end[] = { "hyprctl", "dispatch", "hl.dsp.exit()", NULL };
	char *asking[] = { quiet[0], quiet[2], quiet[3], NULL };
	char *note[] = { "notify-send", off ? "Couldn't shut down" : "Couldn't restart",
			 "Something on this computer stopped it. Your work is still open.",
			 NULL };
	struct pollfd dark = { .events = POLLIN };
	pid_t picture = -1;
	int told[2];

	if (pipe2(told, O_CLOEXEC) == 0) {
		picture = fork();
		if (picture == 0) {
			signal(SIGTERM, SIG_IGN);
			signal(SIGPIPE, SIG_IGN);
			close(told[0]);
			_exit(leave_desktop(told[1], signing_out));
		}
		close(told[1]);
		dark.fd = told[0];
		if (picture > 0)
			poll(&dark, 1, LEAVE_WAIT_MS);
	}
	if (signing_out) {
		run(between);
		if (run(end) == 0) {
			if (picture > 0)
				waitpid(picture, NULL, 0);
			return 0;
		}
		if (picture > 0)
			kill(picture, SIGKILL);
		return 1;
	}
	if (run(quiet) == 0) {
		if (picture > 0)
			waitpid(picture, NULL, 0);
		return 0;
	}
	if (picture > 0) {
		kill(picture, SIGKILL);
		waitpid(picture, NULL, 0);
	}
	if (run(asking) == 0)
		return 0;
	run(note);
	return 1;
}

/* `tenrin start-up` leaves this while the next start may fail. */
#define START_UP_PROBLEM "/var/lib/tenrin/start-up-problem"
#define ASK_FIRST "/usr/lib/tenrin/tenrin-leave-stopped"

static const char *leaving_words(const char *how)
{
	if (!strcmp(how, "poweroff"))
		return "Shutting down";
	if (!strcmp(how, "reboot") || !strcmp(how, "firmware"))
		return "Restarting";
	if (!strcmp(how, "signout"))
		return "Signing out";
	return NULL;
}

int main(int argc, char **argv)
{
	struct picture picture;

	if (argc == 2 && !strcmp(argv[1], "--release"))
		return release();
	/* For tenrin-start-desktop: is a picture up for the desktop to carry on? */
	if (argc == 2 && !strcmp(argv[1], "--covered"))
		return cover_elapsed() < COVER_LIMIT_MS ? 0 : 1;
	if (argc == 2 && !strcmp(argv[1], "front"))
		return come_to_front();
	if (argc == 3 && !strcmp(argv[1], "between")) {
		signal(SIGUSR1, on_switch_away);
		signal(SIGUSR2, SIG_IGN);
		signal(SIGTERM, on_signal);
		signal(SIGINT, on_signal);
		picture = load_png("name.png");
		if (!picture.master)
			return 1;
		if (!strcmp(argv[2], "signout"))
			return leave_console(&picture, draw_name, true);
		/* From the sign-in screen to the desktop, keeping the still name up. */
		mark_start_up(true);
		leave_signin_for_own_console();
		ready();
		return cover_between_signin(&picture);
	}
	if (argc == 4 && !strcmp(argv[1], "leave") && !strcmp(argv[3], "anyway") &&
	    (leaving = leaving_words(argv[2])))
		return leave(argv[2]);
	if (argc == 3 && (leaving = leaving_words(argv[2]))) {
		if (!strcmp(argv[1], "leave")) {
			if (strcmp(argv[2], "signout") && access(START_UP_PROBLEM, F_OK) == 0)
				execl(ASK_FIRST, ASK_FIRST, argv[2], NULL);
			return leave(argv[2]);
		}
		if (strcmp(argv[1], "leaving"))
			leaving = NULL;
	}
	if (!leaving && !(argc == 2 && !strcmp(argv[1], "desktop"))) {
		fputs("usage: tenrin-cover desktop\n"
		      "       tenrin-cover leave poweroff | reboot | firmware [anyway]\n"
		      "       tenrin-cover leave signout\n"
		      "       tenrin-cover leaving poweroff | reboot\n"
		      "       tenrin-cover between signout | signin\n"
		      "       tenrin-cover front\n", stderr);
		return 2;
	}
	if (!leaving && cover_elapsed() >= COVER_LIMIT_MS)
		return 0;
	signal(SIGTERM, on_signal);
	signal(SIGINT, on_signal);

	if (!leaving)
		return cover_desktop();
	picture = load_png("emblem.png");
	if (!picture.master)
		return 1;
	return leave_console(&picture, draw_emblem, false);
}
