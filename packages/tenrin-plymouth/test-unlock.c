/* Checks for tenrin-unlock that need no screen, keyboard or disk: accents typed
 * with two keys, DRM mode selection, handoff socket handshake, and where things
 * go on screens of every size. Run by `make check`. */
#define _GNU_SOURCE
#include <sys/wait.h>
#define main unlock_main
#include "tenrin-unlock.c"
#undef main

static int failed;

static void check(bool ok, const char *what)
{
	if (!ok) {
		fprintf(stderr, "FAIL %s\n", what);
		failed++;
	}
}

static void open_layout(struct keys *k, const char *layout, const char *variant,
			const char *table)
{
	struct xkb_rule_names names = { .rules = "evdev", .model = "pc105",
					.layout = layout, .variant = variant };

	memset(k, 0, sizeof *k);
	k->ctx = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
	k->keymap = xkb_keymap_new_from_names(k->ctx, &names,
					      XKB_KEYMAP_COMPILE_NO_FLAGS);
	if (!k->keymap) {
		fprintf(stderr, "FAIL no layout %s\n", layout);
		exit(1);
	}
	k->state = xkb_state_new(k->keymap);
	accents_open(k, table);
}

static void tap(struct ui *ui, struct keys *k, int code, bool shift)
{
	if (shift)
		xkb_state_update_key(k->state, KEY_LEFTSHIFT + 8, XKB_KEY_DOWN);
	xkb_state_update_key(k->state, (xkb_keycode_t)code + 8, XKB_KEY_DOWN);
	ui_type(ui, k, (xkb_keycode_t)code + 8);
	xkb_state_update_key(k->state, (xkb_keycode_t)code + 8, XKB_KEY_UP);
	if (shift)
		xkb_state_update_key(k->state, KEY_LEFTSHIFT + 8, XKB_KEY_UP);
}

/* Negative codes are typed with Shift. */
static void types(const char *layout, const char *variant, const char *table,
		  int one, int two, const char *want)
{
	struct keys k;
	struct ui ui;
	char what[160];

	memset(&ui, 0, sizeof ui);
	open_layout(&k, layout, variant, table);
	tap(&ui, &k, abs(one), one < 0);
	tap(&ui, &k, abs(two), two < 0);
	snprintf(what, sizeof what, "%s %d %d should type '%s'", layout, one, two,
		 want);
	check(!strcmp(ui.password, want), what);
	keys_close(&k);
}

/* A key that is no accent must type the same with and without the table. */
static void same_keys(const char *layout)
{
	struct keys with, without;
	int code, shift, compared = 0;

	open_layout(&with, layout, NULL, ACCENTS);
	open_layout(&without, layout, NULL, "/nowhere");
	for (code = KEY_1; code <= KEY_102ND; code++)
		for (shift = 0; shift < 2; shift++) {
			struct ui a, b;
			char what[80];

			memset(&a, 0, sizeof a);
			memset(&b, 0, sizeof b);
			tap(&a, &with, code, shift);
			if (accent_drop(&with))
				continue;
			tap(&b, &without, code, shift);
			snprintf(what, sizeof what, "%s key %d changed", layout, code);
			check(!strcmp(a.password, b.password), what);
			compared += a.pass_len > 0;
		}
	check(compared > 80, "too few keys compared");
	keys_close(&with);
	keys_close(&without);
}

static void accents(void)
{
	static const char *const layouts[] = { "be", "de", "dk", "es", "fi",
					       "fr", "gb", "ie", "it", "nl",
					       "no", "pt", "se", "us" };
	struct keys k;
	struct ui ui;
	size_t i;

	for (i = 0; i < sizeof layouts / sizeof *layouts; i++)
		same_keys(layouts[i]);
	types("es", NULL, ACCENTS, KEY_APOSTROPHE, KEY_E, "é");
	types("es", NULL, ACCENTS, KEY_APOSTROPHE, -KEY_E, "É");
	types("fr", NULL, ACCENTS, KEY_LEFTBRACE, KEY_E, "ê");
	types("fr", NULL, ACCENTS, -KEY_LEFTBRACE, KEY_I, "ï");
	types("de", NULL, ACCENTS, KEY_EQUAL, KEY_A, "á");
	types("de", NULL, ACCENTS, KEY_GRAVE, KEY_SPACE, "^");
	types("us", "intl", ACCENTS, KEY_APOSTROPHE, KEY_E, "é");
	/* Two that make nothing type nothing; with no table, as before */
	types("es", NULL, ACCENTS, KEY_APOSTROPHE, KEY_Q, "");
	types("es", NULL, "/nowhere", KEY_APOSTROPHE, KEY_E, "e");

	memset(&ui, 0, sizeof ui);
	open_layout(&k, "es", NULL, ACCENTS);
	tap(&ui, &k, KEY_APOSTROPHE, false);
	check(ui.pass_len == 0, "a half-typed accent was added");
	check(accent_drop(&k), "a half-typed accent was not dropped");
	check(!accent_drop(&k), "an accent was dropped twice");
	tap(&ui, &k, KEY_E, false);
	check(!strcmp(ui.password, "e"), "a dropped accent came back");
	/* A full box must not take half a letter */
	memset(ui.password, 'a', PASS_MAX - 1);
	ui.pass_len = PASS_MAX - 1;
	tap(&ui, &k, KEY_APOSTROPHE, false);
	tap(&ui, &k, KEY_E, false);
	check(ui.pass_len == PASS_MAX - 1, "a letter was split at the limit");
	keys_close(&k);
}

static bool near(double a, double b)
{
	return fabs(a - b) <= 1;
}

/* The first and last column or row with anything drawn on it. */
static void extent(cairo_surface_t *img, bool rows, int from, int to, int *first, int *last)
{
	const unsigned char *data = cairo_image_surface_get_data(img);
	int stride = cairo_image_surface_get_stride(img);
	int w = cairo_image_surface_get_width(img), x, y;

	*first = -1, *last = -1;
	for (y = from; y < to; y++)
		for (x = 0; x < w; x++) {
			const uint32_t *dot = (const void *)(data + y * stride + x * 4);
			int at = rows ? y : x;
			if (((*dot >> 8) & 255) < 60)
				continue;
			if (*first < 0 || at < *first)
				*first = at;
			if (at > *last)
				*last = at;
		}
}

/* Mode selection must match Hyprland's default preferred mode so AQ_SPLASH_ADOPT
 * keeps the picture without a modeset. */
static void drm_modes(void)
{
	drmModeModeInfo modes[3];
	drmModeModeInfo cur, out;

	memset(modes, 0, sizeof modes);
	modes[0].hdisplay = 1280;
	modes[0].vdisplay = 720;
	modes[0].vrefresh = 60;
	modes[1].hdisplay = 1920;
	modes[1].vdisplay = 1080;
	modes[1].vrefresh = 60;
	modes[1].type = DRM_MODE_TYPE_PREFERRED;
	modes[2].hdisplay = 1920;
	modes[2].vdisplay = 1080;
	modes[2].vrefresh = 120;
	modes[2].type = DRM_MODE_TYPE_PREFERRED;

	check(!drm_choose_mode(modes, 0, NULL, &out), "empty mode list accepted");

	/* Picks first preferred mode when nothing current is preferred. */
	cur = modes[0];
	check(drm_choose_mode(modes, 3, &cur, &out) && out.hdisplay == 1920 &&
		      out.vrefresh == 60,
	      "did not pick preferred mode over non-preferred current");

	/* Keeps the current mode if it is itself preferred. */
	cur = modes[2];
	check(drm_choose_mode(modes, 3, &cur, &out) && out.vrefresh == 120,
	      "did not keep preferred current mode");

	/* Falls back to first mode when none is marked preferred. */
	modes[1].type = 0;
	modes[2].type = 0;
	check(drm_choose_mode(modes, 3, NULL, &out) && out.hdisplay == 1280,
	      "did not fall back to first mode");
}

/* The handoff socket must cleanly confirm handoff and reject absent sockets. */
static void handoff_socket(void)
{
	char path[128];
	struct sockaddr_un addr;
	int srv, status;
	pid_t pid;

	snprintf(path, sizeof path, "/tmp/tenrin-test-splash-%ld.sock", (long)getpid());
	unlink(path);

	check(request_handoff_at(path) == 1, "missing socket reported handoff ok");

	srv = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
	check(srv >= 0, "could not create test handoff socket");
	memset(&addr, 0, sizeof addr);
	addr.sun_family = AF_UNIX;
	copy(addr.sun_path, sizeof addr.sun_path, path);
	check(bind(srv, (struct sockaddr *)&addr, sizeof addr) == 0 && listen(srv, 2) == 0,
	      "could not bind test handoff socket");

	pid = fork();
	if (pid == 0)
		_exit(request_handoff_at(path));
	check(pid > 0, "fork failed in handoff test");
	{
		struct pollfd pfd = { .fd = srv, .events = POLLIN };
		int client = -1;

		if (poll(&pfd, 1, 1000) > 0)
			client = splash_sock_accept_handoff(srv);
		check(client >= 0, "daemon did not accept handoff");
		if (client >= 0) {
			if (write(client, "ok\n", 3) < 0) {
			}
			close(client);
		}
	}
	waitpid(pid, &status, 0);
	check(WIFEXITED(status) && WEXITSTATUS(status) == 0, "client did not receive ok");
	close(srv);
	unlink(path);
}

/* Draws both screens and measures them. With a folder, keeps the pictures. */
static void layout(int width, int height, double mm, const char *folder)
{
	const struct lines *lines = &disk_lines;
	static const char *const files[] = { "emblem.png", "name.png", "lock.png", "error.png" };
	struct picture emblem;
	static const char *const shots[] = { "ready", "typed", "wrong", "not-sent", "long", "checking", "wrong-twice" };
	cairo_surface_t *made[4];
	struct pictures pics;
	struct places p;
	struct screen s = { .width = width, .height = height };
	struct keys k;
	struct ui ui;
	char path[512];
	int a, b, c, d, i;

	/* This screen's size, and not that of the computer running the check. */
	known_w = width;
	known_h = height;
	known = scale_for(width, height, mm);
	p = places_on(width, height);

	for (i = 0; i < 4; i++) {
		snprintf(path, sizeof path, "assets/%s", files[i]);
		made[i] = cairo_image_surface_create_from_png(path);
		if (cairo_surface_status(made[i]) != CAIRO_STATUS_SUCCESS) {
			fprintf(stderr, "FAIL no %s: run make pictures\n", path);
			exit(1);
		}
	}
	emblem = (struct picture){ made[0], NULL };
	pics = (struct pictures){ { made[1], NULL }, { made[2], NULL }, { made[3], NULL } };
	s.draw = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, width, height);
	s.cr = cairo_create(s.draw);
	memset(&k, 0, sizeof k);

	draw_emblem(s.cr, width, height, &emblem);
	cairo_surface_flush(s.draw);
	extent(s.draw, false, 0, height, &a, &b);
	check(near((a + b + 1) / 2.0, width / 2.0), "the emblem is off centre across");
	/* Its soft edges can add a dot on each side. */
	check(fabs(b - a + 1 - 160 * p.scale) <= 2.5, "the emblem is the wrong size");
	extent(s.draw, true, 0, height, &a, &b);
	check(near((a + b + 1) / 2.0, height / 2.0), "the emblem is off centre down");
	if (folder) {
		snprintf(path, sizeof path, "%s/%dx%d-emblem.png", folder, width, height);
		cairo_surface_write_to_png(s.draw, path);
	}

	/* The still name and tagline alone, as shown from unlock until desktop fade */
	draw_name(s.cr, width, height, &pics.name);
	cairo_surface_flush(s.draw);
	extent(s.draw, true, 0, height, &a, &b);
	check(a == p.name_y && near((a + p.box_y + p.box_h) / 2.0, height / 2.0),
	      "the name and the box are off centre down");
	extent(s.draw, false, 0, height, &a, &b);
	check(near(a + b + 1, width), "the name is off centre across");
	if (folder) {
		snprintf(path, sizeof path, "%s/%dx%d-name.png", folder, width, height);
		cairo_surface_write_to_png(s.draw, path);
	}
	extent(s.draw, true, p.box_y, height, &c, &d);
	check(c < 0, "something is under the name while starting up");

	for (i = 0; i < 7; i++) {
		memset(&ui, 0, sizeof ui);
		ui.lines = lines;
		k.layout_count = (i == 2 || i == 6) ? 2 : 1;
		k.caps = k.caps_known = (i == 2 || i == 6);
		snprintf(k.layouts[0], sizeof k.layouts[0], "English (UK)");
		ui.situation = (i == 2 || i == 6) ? WRONG : i == 3 ? NOT_SENT :
			       i == 5 ? CHECKING : READY;
		ui.wrong_count = i == 2 ? 1 : i == 6 ? 2 : 0;
		ui.sent = i == 5 ? 12 : 0;
		ui.pass_len = i == 1 ? 12 : i == 4 ? 200 : 0;
		memset(ui.password, 'a', (size_t)ui.pass_len);
		draw_ui(&s, &ui, &k, &pics);
		cairo_surface_flush(s.draw);
		if (folder) {
			snprintf(path, sizeof path, "%s/%dx%d-%s.png", folder, width,
				 height, shots[i]);
			cairo_surface_write_to_png(s.draw, path);
		}
		extent(s.draw, false, (int)p.name_y - 1, (int)p.box_y - 1, &a, &b);
		extent(s.draw, false, (int)p.box_y, (int)(p.box_y + p.box_h), &c, &d);
		check(near(a, c) && near(b, d), "the name and the box are not in line");
		check(near(a + b + 1, width), "the box is off centre");
		check(near(d - c + 1, p.w), "something is outside the box");
		extent(s.draw, false, (int)(p.box_y + p.box_h) + 1, height, &a, &b);
		check(a >= 0 && b < width && b - a <= p.w, "a line is wider than the box");
		extent(s.draw, true, 0, height, &a, &b);
		check(a == p.name_y && b < height - 8, "the name moved, or a line is cut off");
	}
	for (i = 0; i < 4; i++)
		cairo_surface_destroy(made[i]);
	cairo_destroy(s.cr);
	cairo_surface_destroy(s.draw);
}

/* The sizes the lock screen and the desktop would have. */
static void scales(void)
{
	static const struct { int w, h; double mm, scale; } screens[] = {
		{ 1920, 1080, 354, 1.2 },	/* a 14-inch laptop */
		{ 1920, 1080, 604, 1 },		/* a 24-inch desk screen */
		{ 2560, 1440, 685, 1 },		/* 27 inches */
		{ 3840, 2160, 685, 1.2 },	/* 27 inches, 4K */
		{ 3840, 2160, 354, 1.5 },		/* a 14-inch laptop, 4K */
		{ 1080, 1920, 604, 1 },		/* on its side */
		{ 3840, 2160, 0, 2 },		/* it doesn't say */
		{ 1366, 768, 0, 1 },
		{ 1280, 800, 150, 1.5 },	/* very small: only what fits */
	};
	size_t i;
	struct report r;

	for (i = 0; i < sizeof screens / sizeof *screens; i++)
		check(fabs(scale_for(screens[i].w, screens[i].h, screens[i].mm) -
			   screens[i].scale) < 0.07, "the wrong size for a screen");
	check(!report_read("/dev/zero", 0, &r), "nonsense taken for a screen's report");
}

int main(int argc, char **argv)
{
	static const int sizes[][2] = { { 640, 480 }, { 800, 600 }, { 1024, 768 },
					{ 1280, 800 }, { 1366, 768 }, { 1920, 1080 },
					{ 1920, 1200 }, { 2560, 1600 }, { 3440, 1440 },
					{ 3840, 2160 }, { 1080, 1920 }, { 400, 800 } };
	size_t i;

	/* Repeated failures raise wrong_count so the recovery hint appears. */
	{
		struct ui u;
		ui_open(&u, &disk_lines);
		check(u.wrong_count == 0, "wrong_count did not start at 0");
		ui_refuse(&u);
		check(u.wrong_count == 1 && u.situation == WRONG, "first refuse did not count");
		ui_refuse(&u);
		check(u.wrong_count == 2 && u.lines->recovery_hint != NULL,
		      "second refuse did not reach recovery hint threshold");
	}

	accents();
	scales();
	drm_modes();
	handoff_socket();
	for (i = 0; i < sizeof sizes / sizeof *sizes; i++)
		layout(sizes[i][0], sizes[i][1], 0, argc > 1 ? argv[1] : NULL);
	/* The same dots on a small screen, where everything is bigger. */
	layout(1280, 800, 150, NULL);
	layout(1920, 1200, 354, NULL);
	layout(3840, 2160, 685, NULL);
	layout(1920, 1080, 354, argc > 2 ? argv[2] : NULL);
	if (failed)
		return 1;
	puts("tenrin-unlock checks passed");
	return 0;
}
