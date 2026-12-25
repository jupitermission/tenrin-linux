/* Tenrin's single start-up program: from the disk password straight through
 * switch-root until Hyprland adopts the screen.
 *
 * systemd still asks for the disk password (/run/systemd/ask-password). This
 * program opens the display first (DRM dumb buffers via libdrm, falling back
 * to /dev/fb0), puts the still orange name and white tagline on screen before
 * opening keyboards, handles the disk password when asked, then stays alive
 * across switch-root showing the still name and tagline with no handover until
 * tenrin-start-desktop asks it to hand off via /run/tenrin/splash.sock.
 *
 * On handoff it closes active DRM framebuffers with DRM_IOCTL_MODE_CLOSEFB and
 * drops DRM master so Hyprland (AQ_SPLASH_ADOPT=1) adopts the exact lit frame
 * with zero modeset and zero blink. If graphics fail, the keyboard cannot be
 * taken, or the kernel line has tenrin.unlock=text, the plain-text prompt still
 * unlocks.
 */

#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <linux/vt.h>
#include "drm-display.h"
#include "password.h"

#define ASK_DIR "/run/systemd/ask-password"
#define ACTIVE_PATH "/run/tenrin/unlock.active"

static const struct lines disk_lines = {
	.ready = "Enter the disk password to start Tenrin.",
	.checking = "Checking the disk password…",
	.wrong = "Wrong disk password. Try again.",
	.not_sent = "Password not checked. Try again.",
	.recovery_hint = "Forgotten it? Enter your recovery key.",
};

struct ask {
	char file[256];
	char socket[256];
	char message[512];
	pid_t pid;
	uint64_t not_after;
};

struct render_ctx {
	bool show_ui;
	struct ui *ui;
	const struct keys *keys;
	struct pictures *pics;
};

static volatile sig_atomic_t stop;

static void on_signal(int sig)
{
	stop = sig;
}

static uint64_t now_us(void)
{
	struct timespec ts;
	clock_gettime(CLOCK_MONOTONIC, &ts);
	return (uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u;
}

static bool cmdline_has(const char *flag)
{
	FILE *f = fopen("/proc/cmdline", "re");
	char line[4096];
	bool found = false;

	if (!f)
		return false;
	if (fgets(line, sizeof line, f) && strstr(line, flag))
		found = true;
	fclose(f);
	return found;
}

static void mark_active(bool on)
{
	int fd;

	if (on) {
		if (start_up_dir_run >= 0) {
			mkdirat(start_up_dir_run, "tenrin", 0755);
			fd = openat(start_up_dir_run, "tenrin/unlock.active",
				    O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
		} else {
			mkdir_p("/run/tenrin");
			fd = open(ACTIVE_PATH, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
		}
		if (fd >= 0) {
			if (write(fd, "1\n", 2) < 0) {
			}
			close(fd);
		}
	} else {
		if (start_up_dir_run >= 0)
			unlinkat(start_up_dir_run, "tenrin/unlock.active", 0);
		else
			unlink(ACTIVE_PATH);
	}
}

/* --- handoff socket --- */

static int splash_sock_open(void)
{
	struct sockaddr_un addr;
	int fd;

	mkdir_p("/run/tenrin");
	unlink(SPLASH_SOCK);
	fd = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
	if (fd < 0)
		return -1;
	memset(&addr, 0, sizeof addr);
	addr.sun_family = AF_UNIX;
	copy(addr.sun_path, sizeof addr.sun_path, SPLASH_SOCK);
	if (bind(fd, (struct sockaddr *)&addr, sizeof addr) != 0 ||
	    chmod(SPLASH_SOCK, 0666) != 0 || listen(fd, 4) != 0) {
		close(fd);
		unlink(SPLASH_SOCK);
		return -1;
	}
	return fd;
}

static void splash_sock_close(int fd)
{
	if (fd >= 0)
		close(fd);
	if (start_up_dir_run >= 0)
		unlinkat(start_up_dir_run, "tenrin/splash.sock", 0);
	else
		unlink(SPLASH_SOCK);
}

/* Check for a handoff request on splash.sock. Returns the accepted client fd
 * if "handoff" was received (caller writes "ok\n" and closes after dropping
 * DRM master), or -1 otherwise. */
static int splash_sock_accept_handoff(int srv)
{
	int client;
	char buf[32];
	struct pollfd pfd;
	ssize_t n;

	if (srv < 0)
		return -1;
	client = accept4(srv, NULL, NULL, SOCK_CLOEXEC);
	if (client < 0)
		return -1;
	pfd = (struct pollfd){ .fd = client, .events = POLLIN };
	if (poll(&pfd, 1, 200) <= 0) {
		close(client);
		return -1;
	}
	n = read(client, buf, sizeof buf - 1);
	if (n <= 0) {
		close(client);
		return -1;
	}
	buf[n] = 0;
	if (!strncmp(buf, "handoff", 7))
		return client;
	close(client);
	return -1;
}

/* Client side: `tenrin-unlock --handoff`, called by tenrin-start-desktop right
 * before starting Hyprland. Returns 0 if the start-up daemon handed off a lit
 * screen, 1 if no daemon was running or handoff did not complete. */
static int request_handoff_at(const char *sock_path)
{
	struct sockaddr_un addr;
	struct pollfd pfd;
	char buf[32];
	ssize_t n;
	int fd;

	fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
	if (fd < 0)
		return 1;
	memset(&addr, 0, sizeof addr);
	addr.sun_family = AF_UNIX;
	if (strlen(sock_path) >= sizeof addr.sun_path) {
		close(fd);
		return 1;
	}
	copy(addr.sun_path, sizeof addr.sun_path, sock_path);
	if (connect(fd, (struct sockaddr *)&addr, sizeof addr) != 0) {
		close(fd);
		return 1;
	}
	if (write(fd, "handoff\n", 8) != 8) {
		close(fd);
		return 1;
	}
	pfd = (struct pollfd){ .fd = fd, .events = POLLIN };
	if (poll(&pfd, 1, 1500) <= 0) {
		close(fd);
		return 1;
	}
	n = read(fd, buf, sizeof buf - 1);
	close(fd);
	if (n <= 0)
		return 1;
	buf[n] = 0;
	return !strncmp(buf, "ok", 2) ? 0 : 1;
}

/* --- password agent --- */

static bool parse_ask(const char *name, struct ask *a)
{
	char rel[300], abs_path[320];
	int fd;
	FILE *f;
	char line[1024];
	bool in_ask = false;

	memset(a, 0, sizeof *a);
	copy(a->file, sizeof a->file, name);
	snprintf(rel, sizeof rel, "systemd/ask-password/%s", name);
	snprintf(abs_path, sizeof abs_path, "%s/%s", ASK_DIR, name);
	fd = open_at_or(start_up_dir_run, rel, abs_path, O_RDONLY | O_CLOEXEC);
	if (fd < 0)
		return false;
	f = fdopen(fd, "r");
	if (!f) {
		close(fd);
		return false;
	}
	while (fgets(line, sizeof line, f)) {
		char *nl = strchr(line, '\n');
		if (nl)
			*nl = 0;
		if (line[0] == '[') {
			in_ask = !strcmp(line, "[Ask]");
			continue;
		}
		if (!in_ask)
			continue;
		if (!strncmp(line, "Socket=", 7))
			copy(a->socket, sizeof a->socket, line + 7);
		else if (!strncmp(line, "Message=", 8))
			copy(a->message, sizeof a->message, line + 8);
		else if (!strncmp(line, "PID=", 4))
			a->pid = (pid_t)atoi(line + 4);
		else if (!strncmp(line, "NotAfter=", 9))
			a->not_after = strtoull(line + 9, NULL, 10);
	}
	fclose(f);
	if (!a->socket[0])
		return false;
	if (a->pid > 0 && kill(a->pid, 0) < 0 && errno == ESRCH)
		return false;
	if (a->not_after && now_us() > a->not_after)
		return false;
	return true;
}

static bool find_ask(struct ask *a)
{
	DIR *dir = opendir_at_or(start_up_dir_run, "systemd/ask-password", ASK_DIR);
	struct dirent *ent;

	if (!dir)
		return false;
	while ((ent = readdir(dir))) {
		if (strncmp(ent->d_name, "ask.", 4))
			continue;
		if (parse_ask(ent->d_name, a)) {
			closedir(dir);
			return true;
		}
	}
	closedir(dir);
	return false;
}

static bool ask_still_there(const struct ask *a)
{
	char rel[300], abs_path[320];

	if (start_up_dir_run >= 0) {
		snprintf(rel, sizeof rel, "systemd/ask-password/%s", a->file);
		return faccessat(start_up_dir_run, rel, F_OK, 0) == 0;
	}
	snprintf(abs_path, sizeof abs_path, "%s/%s", ASK_DIR, a->file);
	return access(abs_path, F_OK) == 0;
}

static bool send_password(const struct ask *a, const char *password)
{
	int fd;
	struct sockaddr_un addr;
	char packet[PASS_MAX + 2];
	size_t n;
	ssize_t sent;

	/* Never wait here: a stuck handover must say so, not freeze the screen. */
	fd = socket(AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
	if (fd < 0)
		return false;
	memset(&addr, 0, sizeof addr);
	addr.sun_family = AF_UNIX;
	if (strlen(a->socket) >= sizeof addr.sun_path) {
		close(fd);
		return false;
	}
	copy(addr.sun_path, sizeof addr.sun_path, a->socket);
	packet[0] = '+';
	n = strlen(password);
	if (n > PASS_MAX)
		n = PASS_MAX;
	memcpy(packet + 1, password, n);
	sent = sendto(fd, packet, n + 1, 0, (struct sockaddr *)&addr, sizeof addr);
	wipe(packet, sizeof packet);
	close(fd);
	return sent == (ssize_t)(n + 1);
}

static bool ui_answer(struct ui *ui, const struct ask *a)
{
	bool sent = send_password(a, ui->password);

	ui->sent = char_count(ui);
	ui_wipe_password(ui);
	ui->situation = sent ? CHECKING : NOT_SENT;
	if (!sent)
		say("could not hand the password over, asking again");
	return sent;
}

/* --- drawing --- */

static void render_frame(cairo_t *cr, int width, int height, void *data)
{
	struct render_ctx *ctx = data;

	if (ctx->show_ui)
		draw_ui_on(cr, width, height, ctx->ui, ctx->keys, ctx->pics);
	else
		draw_name(cr, width, height, &ctx->pics->name);
}

static void present_screen(bool use_drm, struct drm_display *drm, struct screen *fb,
			   struct render_ctx *ctx)
{
	if (use_drm) {
		if (!drm_present(drm, render_frame, ctx))
			drm_scan(drm);
	} else {
		render_frame(fb->cr, fb->width, fb->height, ctx);
		screen_blit(fb);
	}
}

/* After handing off DRM master to Hyprland, keep the non-master DRM fd open
 * briefly until tenrin-cover desktop signals "done" (or up to 6 s) so the
 * kernel never runs drm_lastclose() before Hyprland opens the DRM card. */
static void hold_until_desktop_ready(struct drm_display *drm, int srv)
{
	uint64_t since = now_ms();

	while (!stop && now_ms() - since < 6000) {
		struct pollfd pfd = { .fd = srv, .events = POLLIN };
		int client;
		char buf[32];
		ssize_t n;

		if (srv < 0) {
			poll(NULL, 0, 100);
			continue;
		}
		if (poll(&pfd, 1, 100) <= 0)
			continue;
		client = accept4(srv, NULL, NULL, SOCK_CLOEXEC);
		if (client < 0)
			continue;
		pfd = (struct pollfd){ .fd = client, .events = POLLIN };
		if (poll(&pfd, 1, 200) > 0) {
			n = read(client, buf, sizeof buf - 1);
			if (n > 0) {
				buf[n] = 0;
				if (!strncmp(buf, "done", 4)) {
					if (write(client, "ok\n", 3) < 0) {
					}
					close(client);
					break;
				}
				if (!strncmp(buf, "handoff", 7)) {
					if (write(client, "ok\n", 3) < 0) {
					}
				}
			}
		}
		close(client);
	}
	drm_handoff_finish(drm);
}

static void complete_handoff(bool use_drm, struct drm_display *drm, struct screen *fb,
			     int *srv, int client)
{
	if (use_drm)
		drm_handoff_prepare(drm);
	else
		screen_close(fb, true);
	if (write(client, "ok\n", 3) < 0) {
	}
	close(client);
	say("handed off to desktop");
	if (use_drm)
		hold_until_desktop_ready(drm, *srv);
	splash_sock_close(*srv);
	*srv = -1;
}
static int active_vt(int tty)
{
	struct vt_stat st;

	if (tty < 0)
		return 0;
	return ioctl(tty, VT_GETSTATE, &st) == 0 ? st.v_active : 0;
}

/* Keep the still name and tagline on screen right across switch-root until
 * tenrin-start-desktop requests handoff, a new password is asked for, the user
 * switches VT, or COVER_LIMIT_MS passes. Returns:
 *   1 if handed off cleanly to Hyprland (caller exits 0 with screen kept),
 *   0 if another password prompt appeared (caller returns to unlock UI),
 *  -1 if stopped, timed out, or VT switched (caller restores KD_TEXT). */
static int cover_until_handoff(bool use_drm, struct drm_display *drm, struct screen *fb,
			       struct ask *ask, struct pictures *pics, int *srv, int ino,
			       int start_vt)
{
	uint64_t since = now_ms();
	struct render_ctx ctx = { .show_ui = false, .pics = pics };

	mark_start_up(true);
	present_screen(use_drm, drm, fb, &ctx);

	while (!stop) {
		struct pollfd fds[2];
		int nfds = 0;
		int client;
		int tty = use_drm ? drm->tty : fb->tty;

		if (find_ask(ask))
			return 0;
		if (now_ms() - since >= COVER_LIMIT_MS) {
			say("cover timed out");
			return -1;
		}
		if (start_vt > 0 && tty >= 0) {
			int cur = active_vt(tty);
			if (cur > 0 && cur != start_vt) {
				say("cover ended: VT switched");
				return -1;
			}
		}

		if (*srv >= 0)
			fds[nfds++] = (struct pollfd){ .fd = *srv, .events = POLLIN };
		if (ino >= 0)
			fds[nfds++] = (struct pollfd){ .fd = ino, .events = POLLIN };

		poll(fds, (nfds_t)nfds, 100);

		if (ino >= 0) {
			char buf[4096];
			bool changed = false;

			while (read(ino, buf, sizeof buf) > 0)
				changed = true;
			if (changed) {
				if (use_drm && drm_scan(drm))
					present_screen(true, drm, fb, &ctx);
				else if (!use_drm && screen_follow(fb))
					present_screen(false, drm, fb, &ctx);
			}
		}

		client = splash_sock_accept_handoff(*srv);
		if (client >= 0) {
			/* Ensure the latest outputs show the still name before handoff. */
			if (use_drm && drm_scan(drm))
				present_screen(true, drm, fb, &ctx);
			complete_handoff(use_drm, drm, fb, srv, client);
			return 1;
		}
	}
	if (stop) {
		char msg[64];
		snprintf(msg, sizeof msg, "cover ended: signal %d", (int)stop);
		say(msg);
	}
	return -1;
}

/* Run by systemd after this program stops for any reason. After a clean
 * handoff, /run/tenrin/start-up is still there and Hyprland owns the screen.
 * After a crash, timeout, or emergency stop, give the text console back. */
static int release(void)
{
	const char *result = getenv("SERVICE_RESULT");
	int tty;

	mark_active(false);
	unlink(SPLASH_SOCK);
	if (result && !strcmp(result, "success") && access(START_UP_PATH, F_OK) == 0)
		return 0;
	mark_start_up(false);
	tty = open("/dev/tty0", O_RDWR | O_CLOEXEC | O_NOCTTY);
	if (tty >= 0) {
		ioctl(tty, KDSETMODE, KD_TEXT);
		close(tty);
	}
	return 0;
}

int main(int argc, char **argv)
{
	struct drm_display drm;
	struct screen fb;
	struct keys keys;
	struct ui ui;
	struct ask ask;
	struct pictures pics;
	bool use_drm = false;
	bool have_keys = false;
	bool have_ask = false;
	bool answered = false;
	bool handed_off = false;
	int srv = -1, ino = -1;
	int start_vt = 0;
	uint64_t started_at = now_ms(), last_draw = 0;
	bool dirty = false;
	int rc = 0;

	if (argc > 1) {
		if (!strcmp(argv[1], "--release"))
			return release();
		if (!strcmp(argv[1], "--handoff"))
			return request_handoff_at(argc > 2 ? argv[2] : SPLASH_SOCK);
		return 2;
	}

	signal(SIGTERM, on_signal);
	signal(SIGINT, on_signal);
	signal(SIGPIPE, SIG_IGN);

	if (!no_dumps()) {
		say("cannot turn crash dumps off, leaving the text prompt");
		ready();
		return 0;
	}

	if (cmdline_has("tenrin.unlock=text")) {
		ready();
		return 0;
	}

	/* Keep live handles to /dev, /run and /sys so this single process keeps
	 * working smoothly after switch-root moves those mounts into /sysroot. */
	start_up_dir_dev = open("/dev", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
	start_up_dir_run = open("/run", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
	start_up_dir_sys = open("/sys", O_RDONLY | O_DIRECTORY | O_CLOEXEC);

	memset(&drm, 0, sizeof drm);
	drm.tty = -1;
	memset(&fb, 0, sizeof fb);
	fb.fd = -1;
	fb.tty = -1;

	/* Try DRM first (up to 2 s in fast 25 ms steps), then fall back to /dev/fb0. */
	{
		int i;
		for (i = 0; i < 80; i++) {
			if (drm_open(&drm)) {
				use_drm = true;
				break;
			}
			usleep(25000);
		}
		if (!use_drm) {
			bool opened = false;
			for (i = 0; i < 40; i++) {
				if (screen_open(&fb)) {
					opened = true;
					break;
				}
				usleep(50000);
			}
			if (!opened) {
				say("no display, leaving the text prompt");
				ready();
				return 0;
			}
		}
	}

	FcInit();
	FcConfigAppFontAddFile(FcConfigGetCurrent(),
			       (const FcChar8 *)"/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf");

	pics.name = load_png("name.png");
	pics.lock = load_png("lock.png");
	pics.error = load_png("error.png");
	if (!pics.name.master) {
		say("a picture is missing, leaving the text prompt");
		if (use_drm)
			drm_close(&drm, false);
		else
			screen_close(&fb, false);
		ready();
		return 0;
	}

	/* First frame on screen immediately, before opening keyboards (fast start). */
	say(use_drm ? "display open (DRM)" : "display open (fb0)");
	{
		struct render_ctx first = { .show_ui = false, .pics = &pics };
		present_screen(use_drm, &drm, &fb, &first);
	}
	start_vt = active_vt(use_drm ? drm.tty : fb.tty);
	mark_active(true);
	mark_start_up(true);
	srv = splash_sock_open();
	ready();

	/* Open keyboards after the first frame is already lit. */
	{
		int i;
		bool shared = false;
		for (i = 0; i < 50; i++) {
			if (keys_open(&keys)) {
				have_keys = true;
				break;
			}
			shared = keys.shared;
			keys_close(&keys);
			/* On an unencrypted boot, handoff may arrive before any keyboard
			 * is needed. */
			if (find_ask(&ask))
				usleep(50000);
			else
				usleep(50000);
			if (srv >= 0) {
				int client = splash_sock_accept_handoff(srv);
				if (client >= 0) {
					complete_handoff(use_drm, &drm, &fb, &srv, client);
					handed_off = true;
					goto done;
				}
			}
		}
		if (!have_keys) {
			say(shared ? "cannot take the keyboard, leaving the text prompt"
				   : "no keyboard, leaving the text prompt");
			mark_active(false);
			mark_start_up(false);
			splash_sock_close(srv);
			srv = -1;
			if (use_drm)
				drm_close(&drm, false);
			else
				screen_close(&fb, false);
			return 0;
		}
	}

	accents_open(&keys, ACCENTS);
	ui_open(&ui, &disk_lines);

	ino = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
	if (ino >= 0) {
		mkdir_p(ASK_DIR);
		inotify_add_watch(ino, ASK_DIR, IN_CLOSE_WRITE | IN_MOVED_TO | IN_DELETE);
		inotify_add_watch(ino, "/dev/input", IN_CREATE);
		inotify_add_watch(ino, "/dev/dri", IN_CREATE | IN_DELETE);
		keys_scan(&keys);
	}

	while (!stop) {
		struct pollfd fds[35];
		int nfds = 0;
		uint64_t t = now_ms();

		if (have_keys && keys.shared) {
			say("cannot take a new keyboard, changing to the text prompt");
			rc = 1;
			break;
		}
		if (ui.show && t - ui.shown_at >= SHOW_IDLE_MS) {
			ui.show = false;
			dirty = true;
		}
		if (ui.shake)
			dirty = true;

		if (!have_ask && find_ask(&ask)) {
			have_ask = true;
			if (!keys.have_keyboard) {
				keys_scan(&keys);
				if (!keys.have_keyboard || keys.shared) {
					say("cannot take the keyboard, changing to the text prompt");
					rc = 1;
					break;
				}
			}
			if (answered)
				ui_refuse(&ui);
			else
				ui.situation = READY;
			answered = false;
			dirty = true;
		}
		if (have_ask && !ask_still_there(&ask)) {
			have_ask = false;
			if (answered) {
				int res;

				ui_wipe_password(&ui);
				/* Release keyboard grabs immediately once unlocked, keeping
				 * XKB state and accent table in RAM across switch-root. */
				keys_release_devices(&keys);
				res = cover_until_handoff(use_drm, &drm, &fb, &ask, &pics, &srv,
							  ino, start_vt);
				if (res == 1) {
					handed_off = true;
					break;
				}
				if (res < 0 || stop)
					break;
				/* Another password prompt arrived (wrong password or second disk). */
				have_ask = true;
				keys_scan(&keys);
				if (!keys.have_keyboard || keys.shared) {
					say("cannot take the keyboard, changing to the text prompt");
					rc = 1;
					break;
				}
				ui_refuse(&ui);
				answered = false;
			}
			dirty = true;
		}
		if (have_ask && ask.not_after && now_us() > ask.not_after) {
			have_ask = false;
			dirty = true;
		}

		/* Unencrypted boot: handoff arrives while no disk password was asked. */
		if (!have_ask && !answered && srv >= 0) {
			int client = splash_sock_accept_handoff(srv);
			if (client >= 0) {
				if (have_keys) {
					keys_close(&keys);
					have_keys = false;
				}
				complete_handoff(use_drm, &drm, &fb, &srv, client);
				handed_off = true;
				break;
			}
			/* Safety timeout on an unencrypted boot with no desktop. */
			if (t - started_at >= COVER_LIMIT_MS)
				break;
		}

		if (dirty || t - last_draw > 500) {
			struct render_ctx ctx = {
				.show_ui = have_ask,
				.ui = &ui,
				.keys = &keys,
				.pics = &pics,
			};
			if (have_ask || !answered)
				present_screen(use_drm, &drm, &fb, &ctx);
			last_draw = t;
			dirty = false;
		}

		if (have_keys) {
			int d;
			for (d = 0; d < keys.event_count; d++)
				fds[nfds++] = (struct pollfd){
					.fd = keys.devices[d].fd, .events = POLLIN
				};
		}
		if (ino >= 0)
			fds[nfds++] = (struct pollfd){ .fd = ino, .events = POLLIN };
		if (srv >= 0 && !have_ask)
			fds[nfds++] = (struct pollfd){ .fd = srv, .events = POLLIN };

		poll(fds, (nfds_t)nfds, 50);

		if (ino >= 0) {
			char buf[4096];
			bool changed = false;
			while (read(ino, buf, sizeof buf) > 0)
				changed = true;
			if (changed) {
				if (have_keys)
					keys_scan(&keys);
				if (use_drm && drm_scan(&drm))
					dirty = true;
				else if (!use_drm && screen_follow(&fb))
					dirty = true;
			}
		}

		if (have_keys && keys_read(&keys, &ui, answered && !have_ask, have_ask, &dirty)) {
			struct render_ctx ctx = {
				.show_ui = true,
				.ui = &ui,
				.keys = &keys,
				.pics = &pics,
			};
			ui.sent = char_count(&ui);
			ui.situation = CHECKING;
			present_screen(use_drm, &drm, &fb, &ctx);
			answered = ui_answer(&ui, &ask);
		}
	}

	ui_wipe_password(&ui);
done:
	mark_active(false);
	if (!handed_off) {
		mark_start_up(false);
		splash_sock_close(srv);
	}
	if (ino >= 0)
		close(ino);
	if (have_keys)
		keys_close(&keys);
	if (!handed_off) {
		if (use_drm)
			drm_close(&drm, false);
		else
			screen_close(&fb, false);
	}
	if (start_up_dir_dev >= 0)
		close(start_up_dir_dev);
	if (start_up_dir_run >= 0)
		close(start_up_dir_run);
	if (start_up_dir_sys >= 0)
		close(start_up_dir_sys);
	return rc;
}
