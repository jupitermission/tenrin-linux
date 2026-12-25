/* The password box: the keyboard, the letters typed and the drawing. Shared by
 * tenrin-unlock (the disk's password) and tenrin-signin-screen (yours, after
 * signing out), so the two always look and work the same.
 */

#ifndef TENRIN_PASSWORD_H
#define TENRIN_PASSWORD_H

#include <cairo/cairo.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <fontconfig/fontconfig.h>
#include <glib.h>
#include <linux/input.h>
#include <linux/kd.h>
#include <pango/pangocairo.h>
#include <poll.h>
#include <signal.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/inotify.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <stddef.h>
#include <time.h>
#include <unistd.h>
#include <xkbcommon/xkbcommon-compose.h>
#include <xkbcommon/xkbcommon.h>

#include "start-up.h"

#define PASS_MAX 512
/* How two keys make one letter: the table the desktop's apps use. */
#define ACCENTS "/usr/share/X11/locale/en_US.UTF-8/Compose"
#define SHOW_IDLE_MS 15000

enum situation { READY, CHECKING, WRONG, NOT_SENT };

static void wipe(void *p, size_t n)
{
	explicit_bzero(p, n);
}

/* A crash must not leave a copy of the password behind in a dump. The limit
 * alone does not stop dumps that are piped to a program; the flag does. */
static bool no_dumps(void)
{
	const struct rlimit none = { 0, 0 };

	return prctl(PR_SET_DUMPABLE, 0, 0, 0, 0) == 0 &&
	       setrlimit(RLIMIT_CORE, &none) == 0;
}

static void copy(char *dst, size_t n, const char *src)
{
	if (n == 0)
		return;
	snprintf(dst, n, "%.*s", (int)n - 1, src);
}

static void say(const char *msg)
{
	/* Early on there is no journal, only the kernel's. */
	int fd = open_at_or(start_up_dir_dev, "kmsg", "/dev/kmsg", O_WRONLY | O_CLOEXEC);
	if (fd < 0) {
		fprintf(stderr, "%s\n", msg);
		return;
	}
	dprintf(fd, "tenrin-unlock: %s\n", msg);
	close(fd);
}

/* Tint a Lucide PNG (drawn as dark strokes) with one colour. */
static void paint_icon(cairo_t *cr, struct picture *pic, double x, double y, double size,
		       uint32_t hex)
{
	int dots = (int)round(size);

	if (!pic || !pic->master)
		return;
	set_source(cr, hex);
	cairo_mask_surface(cr, picture_fit(pic, dots, dots), round(x), round(y));
}

static PangoLayout *words(cairo_t *cr, const char *text, double size)
{
	PangoLayout *layout = pango_cairo_create_layout(cr);
	PangoFontDescription *font = pango_font_description_new();

	pango_font_description_set_family(font, "JetBrains Mono");
	pango_font_description_set_absolute_size(font, size * PANGO_SCALE);
	pango_layout_set_font_description(layout, font);
	pango_layout_set_text(layout, text, -1);
	pango_font_description_free(font);
	return layout;
}

static double text_width(cairo_t *cr, const char *text, double size)
{
	PangoLayout *layout = words(cr, text, size);
	int w;

	pango_layout_get_size(layout, &w, NULL);
	g_object_unref(layout);
	return w / (double)PANGO_SCALE;
}

/* The height of JetBrains Mono's capitals, as a part of the size of the words. */
#define CAPITALS 0.73

/* middle: halfway up the capitals, so words line up with what is beside them. */
static void draw_text(cairo_t *cr, const char *text, double x, double middle,
		      double size, uint32_t hex)
{
	PangoLayout *layout = words(cr, text, size);

	set_source(cr, hex);
	cairo_move_to(cr, x, round(middle + size * CAPITALS / 2) -
				     pango_layout_get_baseline(layout) / (double)PANGO_SCALE);
	pango_cairo_show_layout(cr, layout);
	g_object_unref(layout);
}

/* --- keyboard --- */

struct evdev {
	int fd;
	char name[32];
	bool keyboard;
};

struct keys {
	struct xkb_context *ctx;
	struct xkb_keymap *keymap;
	struct xkb_state *state;
	struct xkb_compose_table *accents;
	struct xkb_compose_state *accent; /* NULL without the table */
	char layouts[8][64];
	int layout_count;
	int layout_index;
	bool caps;
	bool caps_known;
	struct evdev devices[32];
	int event_count;
	bool have_keyboard;
	bool shared; /* a keyboard the text console can hear too */
};

static bool bit_set(const unsigned long *bits, unsigned int bit)
{
	return (bits[bit / (8 * sizeof(unsigned long))] >>
		(bit % (8 * sizeof(unsigned long)))) &
	       1ul;
}

static void read_vconsole(char *layout, size_t layout_n, char *variant,
			  size_t variant_n, char *options, size_t options_n)
{
	FILE *f = fopen("/etc/vconsole.conf", "re");
	char line[256];

	snprintf(layout, layout_n, "us");
	variant[0] = 0;
	options[0] = 0;
	if (!f)
		return;
	while (fgets(line, sizeof line, f)) {
		char *nl = strchr(line, '\n');
		if (nl)
			*nl = 0;
		if (!strncmp(line, "XKBLAYOUT=", 10))
			copy(layout, layout_n, line + 10);
		else if (!strncmp(line, "XKBVARIANT=", 11))
			copy(variant, variant_n, line + 11);
		else if (!strncmp(line, "XKBOPTIONS=", 11))
			copy(options, options_n, line + 11);
	}
	fclose(f);
}

static void layout_name(const char *code, char *out, size_t n)
{
	FILE *f = fopen("/usr/share/X11/xkb/rules/evdev.lst", "re");
	char line[256];
	bool in_layout = false;

	copy(out, n, code);
	if (!f)
		return;
	while (fgets(line, sizeof line, f)) {
		if (!strncmp(line, "! layout", 8)) {
			in_layout = true;
			continue;
		}
		if (line[0] == '!') {
			in_layout = false;
			continue;
		}
		if (!in_layout)
			continue;
		char id[64], name[128];
		if (sscanf(line, " %63s %127[^\n]", id, name) == 2 &&
		    !strcmp(id, code)) {
			copy(out, n, name);
			break;
		}
	}
	fclose(f);
}

static void split_layouts(struct keys *k, const char *csv)
{
	char buf[256];
	char *save = NULL;
	char *tok;

	k->layout_count = 0;
	copy(buf, sizeof buf, csv);
	for (tok = strtok_r(buf, ",", &save); tok && k->layout_count < 8;
	     tok = strtok_r(NULL, ",", &save)) {
		while (*tok == ' ')
			tok++;
		layout_name(tok, k->layouts[k->layout_count],
			    sizeof k->layouts[0]);
		k->layout_count++;
	}
	if (k->layout_count == 0) {
		layout_name("us", k->layouts[0], sizeof k->layouts[0]);
		k->layout_count = 1;
	}
}

/* Open every keyboard not already open. Called again whenever one
 * appears: a USB keyboard can arrive after the built-in one. */
static void keys_scan(struct keys *k)
{
	DIR *dir;
	struct dirent *ent;

	dir = opendir_at_or(start_up_dir_dev, "input", "/dev/input");
	if (!dir)
		return;
	while ((ent = readdir(dir)) && k->event_count < 32) {
		char rel[64], path[80];
		struct evdev *dev;
		unsigned long evbits[(EV_MAX + 1) / (8 * sizeof(unsigned long)) + 1];
		unsigned long keybits[(KEY_MAX + 1) / (8 * sizeof(unsigned long)) + 1];
		int fd, i;

		if (strncmp(ent->d_name, "event", 5))
			continue;
		if (snprintf(rel, sizeof rel, "input/%s", ent->d_name) >= (int)sizeof rel ||
		    snprintf(path, sizeof path, "/dev/input/%s", ent->d_name) >= (int)sizeof path)
			continue;
		for (i = 0; i < k->event_count; i++)
			if (!strcmp(k->devices[i].name, ent->d_name))
				break;
		if (i < k->event_count)
			continue;
		fd = open_at_or(start_up_dir_dev, rel, path, O_RDWR | O_NONBLOCK | O_CLOEXEC);
		if (fd < 0)
			continue;
		memset(evbits, 0, sizeof evbits);
		memset(keybits, 0, sizeof keybits);
		if (ioctl(fd, EVIOCGBIT(0, sizeof evbits), evbits) < 0) {
			close(fd);
			continue;
		}
		dev = &k->devices[k->event_count];
		memset(dev, 0, sizeof *dev);
		dev->fd = fd;
		copy(dev->name, sizeof dev->name, ent->d_name);
		if (bit_set(evbits, EV_KEY) &&
		    ioctl(fd, EVIOCGBIT(EV_KEY, sizeof keybits), keybits) >= 0 &&
		    bit_set(keybits, KEY_A))
			dev->keyboard = true;
		if (!dev->keyboard) {
			close(fd);
			continue;
		}
		/* Take the keyboard for this screen alone. Otherwise the text console
		 * behind it keeps a copy of every key, the disk password included.
		 * The kernel gives it back by itself if this program stops. */
		if (ioctl(fd, EVIOCGRAB, 1) < 0) {
			/* Unplugged already is harmless. Anything else is not. */
			if (errno != ENODEV)
				k->shared = true;
			close(fd);
			continue;
		}
		k->have_keyboard = true;
		k->event_count++;
	}
	closedir(dir);
}

/* A keyboard was unplugged. */
static void keys_drop(struct keys *k, int index)
{
	int i;

	close(k->devices[index].fd);
	k->devices[index] = k->devices[--k->event_count];
	k->have_keyboard = false;
	for (i = 0; i < k->event_count; i++)
		if (k->devices[i].keyboard)
			k->have_keyboard = true;
}

/* The kernel no longer sees the keys, so the Caps Lock light is set here. */
static void keys_show_caps(struct keys *k)
{
	struct input_event ev[2];
	int i;

	memset(ev, 0, sizeof ev);
	ev[0].type = EV_LED;
	ev[0].code = LED_CAPSL;
	ev[0].value = k->caps;
	ev[1].type = EV_SYN;
	for (i = 0; i < k->event_count; i++)
		if (k->devices[i].keyboard &&
		    write(k->devices[i].fd, ev, sizeof ev) < 0)
			continue;
}

static bool keys_open(struct keys *k)
{
	char layout[128], variant[128], options[128];
	struct xkb_rule_names names;
	struct dirent *ent;

	memset(k, 0, sizeof *k);
	read_vconsole(layout, sizeof layout, variant, sizeof variant, options,
		      sizeof options);
	split_layouts(k, layout);

	k->ctx = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
	if (!k->ctx)
		return false;
	names.rules = "evdev";
	names.model = "pc105";
	names.layout = layout;
	names.variant = variant[0] ? variant : NULL;
	names.options = options[0] ? options : NULL;
	k->keymap = xkb_keymap_new_from_names(k->ctx, &names,
					      XKB_KEYMAP_COMPILE_NO_FLAGS);
	if (!k->keymap)
		return false;
	k->state = xkb_state_new(k->keymap);
	if (!k->state)
		return false;
	k->layout_index = xkb_state_serialize_layout(k->state, XKB_STATE_LAYOUT_EFFECTIVE);

	keys_scan(k);

	/* Caps Lock LED, when the kernel shows one. */
	{
		DIR *leds = opendir("/sys/class/leds");
		if (leds) {
			while ((ent = readdir(leds))) {
				if (strstr(ent->d_name, "capslock")) {
					char path[128], val = 0;
					int fd;
					if (snprintf(path, sizeof path,
						     "/sys/class/leds/%s/brightness",
						     ent->d_name) >= (int)sizeof path)
						continue;
					fd = open(path, O_RDONLY | O_CLOEXEC);
					if (fd >= 0) {
						if (read(fd, &val, 1) == 1) {
							k->caps = val != '0';
							k->caps_known = true;
						}
						close(fd);
					}
					break;
				}
			}
			closedir(leds);
		}
	}
	return k->have_keyboard && !k->shared;
}

/* Without the table, keys type what they type on their own. */
static void accents_open(struct keys *k, const char *path)
{
	FILE *f = fopen(path, "re");

	if (f) {
		k->accents = xkb_compose_table_new_from_file(
			k->ctx, f, "en_US.UTF-8", XKB_COMPOSE_FORMAT_TEXT_V1,
			XKB_COMPOSE_COMPILE_NO_FLAGS);
		fclose(f);
	}
	if (k->accents)
		k->accent = xkb_compose_state_new(k->accents,
						  XKB_COMPOSE_STATE_NO_FLAGS);
	if (!k->accent)
		say("no accent table, accents typed with two keys will not join");
}

/* Forget a half-typed accent. True if there was one. */
static bool accent_drop(struct keys *k)
{
	bool waiting;

	if (!k->accent)
		return false;
	waiting = xkb_compose_state_get_status(k->accent) == XKB_COMPOSE_COMPOSING;
	xkb_compose_state_reset(k->accent);
	return waiting;
}

/* Release all grabbed keyboards (keeping XKB keymap and accent table in RAM so
 * re-grabbing works even after switch-root without touching /usr/share/X11). */
static void keys_release_devices(struct keys *k)
{
	int i;

	for (i = 0; i < k->event_count; i++) {
		if (k->devices[i].fd >= 0)
			close(k->devices[i].fd);
		k->devices[i].fd = -1;
	}
	k->event_count = 0;
	k->have_keyboard = false;
	k->shared = false;
}

static void keys_close(struct keys *k)
{
	keys_release_devices(k);
	xkb_compose_state_unref(k->accent);
	xkb_compose_table_unref(k->accents);
	if (k->state)
		xkb_state_unref(k->state);
	if (k->keymap)
		xkb_keymap_unref(k->keymap);
	if (k->ctx)
		xkb_context_unref(k->ctx);
	k->accent = NULL;
	k->accents = NULL;
	k->state = NULL;
	k->keymap = NULL;
	k->ctx = NULL;
}

static void keys_switch_layout(struct keys *k)
{
	xkb_layout_index_t n, next;

	if (k->layout_count < 2)
		return;
	n = xkb_keymap_num_layouts(k->keymap);
	if (n < 2)
		return;
	k->layout_index = (k->layout_index + 1) % (int)n;
	next = (xkb_layout_index_t)k->layout_index;
	xkb_state_update_mask(k->state,
			      xkb_state_serialize_mods(k->state, XKB_STATE_MODS_DEPRESSED),
			      xkb_state_serialize_mods(k->state, XKB_STATE_MODS_LATCHED),
			      xkb_state_serialize_mods(k->state, XKB_STATE_MODS_LOCKED),
			      0, 0, next);
}

/* --- the password box --- */

/* What the line under the box says. */
struct lines {
	const char *ready, *checking, *wrong, *not_sent, *recovery_hint;
};

struct ui {
	char password[PASS_MAX + 1];
	int pass_len;
	int sent; /* letters in the one being checked, which is wiped by then */
	bool show;
	uint64_t shown_at;
	enum situation situation;
	int wrong_count;
	int shake;
	uint64_t shake_at;
	const struct lines *lines;
	char note[64]; /* said in place of the line for a wrong password */
	int go_to; /* the text screen asked for with Ctrl+Alt+F1 to F12, or 0 */
};

/* £ or é is one character but several bytes. The bytes after the first all
 * look like 10xxxxxx. */
static bool inside_char(char c)
{
	return ((unsigned char)c & 0xC0) == 0x80;
}

static int char_count(const struct ui *ui)
{
	int i, n = 0;

	for (i = 0; i < ui->pass_len; i++)
		if (!inside_char(ui->password[i]))
			n++;
	return n;
}

static void ui_wipe_password(struct ui *ui)
{
	wipe(ui->password, sizeof ui->password);
	ui->pass_len = 0;
	ui->show = false;
}

/* Add what a key types. A layout may give one key several characters, so the
 * length is checked against the buffer before anything is copied. */
static void ui_add(struct ui *ui, const char *utf, int n)
{
	if (n <= 0 || (unsigned char)utf[0] < 32 || utf[0] == 127 ||
	    ui->pass_len + n > PASS_MAX)
		return;
	memcpy(ui->password + ui->pass_len, utf, (size_t)n);
	ui->pass_len += n;
	ui->password[ui->pass_len] = 0;
	if (ui->situation != CHECKING)
		ui->situation = READY;
	if (ui->show)
		ui->shown_at = now_ms();
}

/* An accent key types nothing until the next key: ´ then e is é. Two that make
 * nothing together type nothing, as in the desktop's apps. */
static void ui_type(struct ui *ui, struct keys *k, xkb_keycode_t key)
{
	char utf[64];
	int n;
	enum xkb_compose_status status = XKB_COMPOSE_NOTHING;

	if (k->accent) {
		xkb_compose_state_feed(k->accent,
				       xkb_state_key_get_one_sym(k->state, key));
		status = xkb_compose_state_get_status(k->accent);
	}
	if (status == XKB_COMPOSE_COMPOSING)
		return;
	if (status == XKB_COMPOSE_COMPOSED)
		n = xkb_compose_state_get_utf8(k->accent, utf, sizeof utf);
	else if (status == XKB_COMPOSE_CANCELLED)
		n = 0;
	else
		n = xkb_state_key_get_utf8(k->state, key, utf, sizeof utf);
	accent_drop(k);
	if (n < (int)sizeof utf)
		ui_add(ui, utf, n);
	wipe(utf, sizeof utf);
}

#define WORDS 16

/* What the box shows: the password itself, or a dot for each letter. */
static void draw_password(cairo_t *cr, const struct ui *ui, double x, double middle,
			  double room, double s)
{
	char dots[PASS_MAX * 3 + 1];
	const char *text = ui->password;
	int letters = ui->situation == CHECKING ? ui->sent : char_count(ui);
	double w = 0;
	int i;

	if (!ui->show || ui->situation == CHECKING) {
		for (i = 0; i < letters; i++)
			memcpy(dots + i * 3, "\u2022", 3);
		dots[i * 3] = 0;
		text = dots;
	}
	cairo_save(cr);
	cairo_rectangle(cr, x, middle - 20 * s, room, 40 * s);
	cairo_clip(cr);
	if (letters) {
		w = text_width(cr, text, WORDS * s) + 2 * s;
		/* A long one moves along, so its end is always in sight. */
		if (w > room - 2 * s)
			x -= w - (room - 2 * s);
		draw_text(cr, text, x, middle, WORDS * s, COL_FOREGROUND);
	} else {
		/* Clear of the cursor */
		draw_text(cr, "Password", x + 8 * s, middle, WORDS * s, COL_SECONDARY);
	}
	if (ui->situation != CHECKING) {
		set_source(cr, COL_FOREGROUND);
		cairo_rectangle(cr, round(x + w), round(middle - 12 * s), round(2 * s),
				round(24 * s));
		cairo_fill(cr);
	}
	cairo_restore(cr);
	wipe(dots, sizeof dots);
}

/* One line in the middle, after a symbol if there is one. */
static void draw_line(cairo_t *cr, int width, double middle, const char *text,
		      double size, double s, uint32_t hex, struct picture *symbol)
{
	double before = symbol ? 28 * s : 0; /* 20 for the symbol, and a gap of 8 */
	double x = (width - text_width(cr, text, size) - before) / 2;

	paint_icon(cr, symbol, x, middle - 10 * s, 20 * s, hex);
	draw_text(cr, text, x + before, middle, size, hex);
}

struct pictures {
	struct picture name, lock, error;
};

static void draw_ui_on(cairo_t *cr, int width, int height, struct ui *ui,
		       const struct keys *k, struct pictures *pics)
{
	struct places p = places_on(width, height);
	double s = p.scale, edge = round(2 * s), pad = (p.box_h - 20 * s) / 2;
	double middle = p.box_y + p.box_h / 2.0, x = p.x, inside;
	/* 24 under the box, then the layout and Caps Lock under that */
	double under = p.box_y + p.box_h + 24 * s + WORDS * CAPITALS * s / 2;
	bool bad = ui->situation == WRONG || ui->situation == NOT_SENT;
	char meta[160] = "";
	const char *line;

	if (ui->shake) {
		static const int steps[] = { -12, 10, -6, 0 };
		uint64_t step = (now_ms() - ui->shake_at) / 55;
		if (step >= 4)
			ui->shake = 0;
		else
			x += round(steps[step] * s);
	}

	draw_name(cr, width, height, &pics->name);

	/* The outline is drawn inside the box, so its edges meet the name's. */
	cairo_rectangle(cr, x + edge / 2, p.box_y + edge / 2, p.w - edge, p.box_h - edge);
	cairo_set_line_width(cr, edge);
	set_source(cr, COL_FOREGROUND);
	cairo_stroke(cr);
	paint_icon(cr, &pics->lock, x + pad, p.box_y + pad, 20 * s, COL_SECONDARY);
	inside = pad + 34 * s;
	draw_password(cr, ui, x + inside, middle, p.w - inside - pad, s);

	if (ui->situation == WRONG)
		line = ui->note[0] ? ui->note : ui->lines->wrong;
	else if (ui->situation == NOT_SENT)
		line = ui->lines->not_sent;
	else if (ui->situation == CHECKING)
		line = ui->lines->checking;
	else
		line = ui->lines->ready;
	draw_line(cr, width, under, line, WORDS * s, s,
		  bad ? COL_CORAL : COL_SECONDARY, bad ? &pics->error : NULL);

	{
		double next_y = under + 32 * s;

		if (ui->wrong_count >= 2 && ui->lines->recovery_hint &&
		    ui->lines->recovery_hint[0]) {
			draw_line(cr, width, next_y, ui->lines->recovery_hint, 14 * s, s,
				  COL_SECONDARY, NULL);
			next_y += 24 * s;
		}
		if (k->layout_count > 1 && k->layout_index >= 0 &&
		    k->layout_index < k->layout_count)
			snprintf(meta, sizeof meta, "Keyboard: %s",
				 k->layouts[k->layout_index]);
		if (k->caps_known && k->caps) {
			if (meta[0])
				strncat(meta, "  ·  ", sizeof meta - strlen(meta) - 1);
			strncat(meta, "Caps Lock on", sizeof meta - strlen(meta) - 1);
		}
		if (meta[0])
			draw_line(cr, width, next_y, meta, 14 * s, s,
				  k->caps_known && k->caps ? COL_FOREGROUND : COL_SECONDARY,
				  NULL);
	}
}

static void draw_ui(struct screen *screen, struct ui *ui, const struct keys *k,
		    struct pictures *pics)
{
	draw_ui_on(screen->cr, screen->width, screen->height, ui, k, pics);
}

/* Take in every key waiting. True if Enter was pressed on a password: the keys
 * after it are left for the next call.
 *
 * held: a password is on its way, so keys are not for this box.
 * asked: there is a question to answer. Typed before it comes, a password is
 * kept for it. */
static bool keys_read(struct keys *k, struct ui *ui, bool held, bool asked, bool *dirty)
{
	int d;

	for (d = 0; d < k->event_count; d++) {
		struct input_event ev;
		ssize_t got;

		while ((got = read(k->devices[d].fd, &ev, sizeof ev)) == (ssize_t)sizeof ev) {
			xkb_keycode_t key = ev.code + 8;
			xkb_keysym_t sym;
			bool press = ev.value == 1;

			if (ev.type != EV_KEY || ev.code >= BTN_MISC)
				continue;
			xkb_state_update_key(k->state, key,
					     ev.value ? XKB_KEY_DOWN : XKB_KEY_UP);
			if (ev.code == KEY_CAPSLOCK && press) {
				k->caps = !k->caps;
				k->caps_known = true;
				keys_show_caps(k);
				*dirty = true;
			}
			if (!press || ui->situation == CHECKING || held)
				continue;
			*dirty = true;
			sym = xkb_state_key_get_one_sym(k->state, key);
			if (sym == XKB_KEY_Tab || sym == XKB_KEY_ISO_Left_Tab) {
				bool shift = xkb_state_mod_name_is_active(
					k->state, XKB_MOD_NAME_SHIFT, XKB_STATE_MODS_EFFECTIVE);
				accent_drop(k);
				if (shift || sym == XKB_KEY_ISO_Left_Tab) {
					keys_switch_layout(k);
				} else {
					ui->show = !ui->show;
					ui->shown_at = now_ms();
				}
			} else if (sym == XKB_KEY_BackSpace) {
				if (!accent_drop(k) && ui->pass_len > 0) {
					bool more;
					do {
						more = inside_char(ui->password[ui->pass_len - 1]);
						ui->password[--ui->pass_len] = 0;
					} while (more && ui->pass_len > 0);
					ui->situation = READY;
				}
			} else if (sym == XKB_KEY_Escape) {
				accent_drop(k);
				ui_wipe_password(ui);
				ui->situation = READY;
			} else if (sym == XKB_KEY_Return || sym == XKB_KEY_KP_Enter) {
				accent_drop(k);
				if (asked && ui->pass_len > 0)
					return true;
			} else if (sym >= XKB_KEY_XF86Switch_VT_1 &&
				   sym <= XKB_KEY_XF86Switch_VT_12) {
				ui->go_to = (int)(sym - XKB_KEY_XF86Switch_VT_1) + 1;
			} else {
				ui_type(ui, k, key);
			}
		}
		if (got < 0 && errno == ENODEV)
			keys_drop(k, d--);
	}
	return false;
}

static void ui_open(struct ui *ui, const struct lines *lines)
{
	memset(ui, 0, sizeof *ui);
	mlock(ui->password, sizeof ui->password);
	ui->situation = READY;
	ui->lines = lines;
}

static void ui_refuse(struct ui *ui)
{
	ui->situation = WRONG;
	ui->wrong_count++;
	ui->shake = 1;
	ui->shake_at = now_ms();
}

#endif
