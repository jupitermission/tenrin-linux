/* Tenrin's sign-in screen, for after signing out or if the desktop stops.
 *
 *   tenrin-signin-screen <user> <command>...   ask for the password, then have
 *                                              greetd run the command
 *   tenrin-signin-screen --release             give the text screen back
 *
 * greetd starts it, as its own user with no rights of its own, checks the
 * password and starts the desktop. This program draws the box, the same one the
 * disk's password has, and hands the password over. The password is never
 * logged, never written to disk, and is wiped after it is handed over. If the
 * screen can't be drawn, or greetd asks something this can't, it ends with 1
 * and tenrin-signin asks in plain text.
 */

#define _GNU_SOURCE
#include "password.h"

#include <sys/wait.h>
#include <sys/sysmacros.h>
#include <linux/vt.h>

#include "greetd.h"

/* Longer than any wait after a wrong password. */
#define ANSWER_LIMIT_MS 60000

static const struct lines signin_lines = {
	.ready = "Enter your password to sign in.",
	.checking = "Checking your password…",
	.wrong = "Wrong password. Try again.",
	.not_sent = "Password not checked. Try again.",
};

/* What greetd was last asked. */
enum asked { NOTHING, TO_START, TO_FORGET, FOR_DESKTOP };

struct signin {
	const char *user;
	char desktop[1024]; /* the message that starts it */
	int fd;
	enum asked asked;
	enum situation after; /* what to say once greetd has forgotten a try */
	uint64_t since;
};

enum outcome { CARRY_ON, SIGNED_IN, GIVE_UP };

static volatile sig_atomic_t stop;

static void on_signal(int sig)
{
	(void)sig;
	stop = 1;
}

/* Too many wrong passwords lock the account for a while. PAM says how long:
 * "(10 minutes left to unlock)". */
static void note_wait(struct ui *ui, const char *text)
{
	const char *p = strchr(text, '(');
	int minutes = p ? atoi(p + 1) : 0;

	if (minutes == 1)
		copy(ui->note, sizeof ui->note, "Too many tries. Wait a minute.");
	else if (minutes > 1 && minutes < 100)
		snprintf(ui->note, sizeof ui->note, "Too many tries. Wait %d minutes.",
			 minutes);
	else if (strstr(text, "locked"))
		copy(ui->note, sizeof ui->note, "Too many tries. Try again later.");
}

static bool signin_ask(struct signin *in, enum asked what, const char *before,
		       const char *text, const char *after)
{
	in->asked = what;
	in->since = now_ms();
	return greetd_send(in->fd, before, text, after);
}

/* Enter was pressed: greetd is told who, and asks for the password in reply. */
static void signin_begin(struct signin *in, struct ui *ui)
{
	ui->note[0] = 0;
	ui->sent = char_count(ui);
	ui->situation = CHECKING;
	if (in->fd < 0)
		in->fd = greetd_open();
	if (in->fd >= 0 && signin_ask(in, TO_START, "{\"type\":\"create_session\",\"username\":\"",
				      in->user, "\"}"))
		return;
	if (in->fd >= 0)
		close(in->fd);
	in->fd = -1;
	in->asked = NOTHING;
	ui_wipe_password(ui);
	ui->situation = NOT_SENT;
	say("greetd can't be reached, asking again");
}

/* greetd wants to be told to forget a try before it takes another. */
static bool signin_forget(struct signin *in, struct ui *ui, enum situation after)
{
	ui_wipe_password(ui);
	in->after = after;
	return signin_ask(in, TO_FORGET, "{\"type\":\"cancel_session\"}", NULL, "");
}

static enum outcome signin_answer(struct signin *in, struct ui *ui)
{
	char text[256];
	enum answer answer = greetd_read(in->fd, text, sizeof text);
	bool sent = true;

	if (answer == GONE)
		return GIVE_UP;
	if (in->asked == TO_FORGET) {
		in->asked = NOTHING;
		ui->situation = in->after;
		if (in->after == WRONG)
			ui_refuse(ui);
		return CARRY_ON;
	}
	if (in->asked == FOR_DESKTOP)
		return answer == DONE ? SIGNED_IN : GIVE_UP;
	switch (answer) {
	case SECRET:
		/* Asked twice, it wants more than a password. */
		if (!ui->pass_len)
			return GIVE_UP;
		sent = signin_ask(in, TO_START,
				  "{\"type\":\"post_auth_message_response\",\"response\":\"",
				  ui->password, "\"}");
		ui_wipe_password(ui);
		break;
	case INFO:
		note_wait(ui, text);
		sent = signin_ask(in, TO_START, "{\"type\":\"post_auth_message_response\"}", NULL, "");
		break;
	case DONE:
		ui_wipe_password(ui);
		sent = signin_ask(in, FOR_DESKTOP, in->desktop, NULL, "");
		break;
	case REFUSED:
		sent = signin_forget(in, ui, WRONG);
		break;
	case FAILED:
		say(text);
		sent = signin_forget(in, ui, NOT_SENT);
		break;
	default: /* a question with an answer to be seen */
		return GIVE_UP;
	}
	return sent ? CARRY_ON : GIVE_UP;
}

static bool desktop_message(struct signin *in, char **command)
{
	size_t at = 0, size = sizeof in->desktop;
	const char *start = "{\"type\":\"start_session\",\"cmd\":[", *end = "],\"env\":[]}";
	int i;

	at = (size_t)snprintf(in->desktop, size, "%s", start);
	for (i = 0; command[i]; i++) {
		at += (size_t)snprintf(in->desktop + at, size - at, i ? ",\"" : "\"");
		if (!json_add(in->desktop, size - 4, &at, command[i]))
			return false;
		at += (size_t)snprintf(in->desktop + at, size - at, "\"");
	}
	if (at + strlen(end) >= size)
		return false;
	strcpy(in->desktop + at, end);
	return true;
}

/* The number of the text screen on show, or 0 if it can't be told. */
static int screen_on_show(int tty)
{
	struct vt_stat st;

	return tty >= 0 && ioctl(tty, VT_GETSTATE, &st) == 0 ? st.v_active : 0;
}

/* The number of our own text screen, on show or not. */
static int screen_of_ours(void)
{
	unsigned int dev = 0;
	int tty = open(console, O_RDWR | O_CLOEXEC | O_NOCTTY), n = 0;

	if (tty < 0)
		return 0;
	if (ioctl(tty, TIOCGDEV, &dev) == 0 && major(dev) == 4 && minor(dev) < 64)
		n = (int)minor(dev);
	close(tty);
	return n;
}

/* Signed in: the name stays, moving, until the desktop has the screen. Without
 * it the desktop starts all the same, after a moment of black. */
static void carry_on_to_desktop(void)
{
	pid_t pid = fork();

	if (pid == 0) {
		execlp("systemctl", "systemctl", "--no-ask-password", "start",
		       "tenrin-between@signin.service", (char *)NULL);
		_exit(127);
	}
	if (pid > 0)
		waitpid(pid, NULL, 0);
}

static int release(void)
{
	int tty = open(console, O_RDWR | O_CLOEXEC | O_NOCTTY);

	if (tty >= 0) {
		ioctl(tty, KDSETMODE, KD_TEXT);
		/* From behind the name signing out left up. */
		if (screen_on_show(tty) == BETWEEN_VT)
			ioctl(tty, VT_ACTIVATE, screen_of_ours());
		close(tty);
	}
	return 0;
}

int main(int argc, char **argv)
{
	struct screen screen;
	struct pictures pics;
	struct keys keys;
	struct ui ui;
	struct signin in = { .fd = -1 };
	enum outcome outcome = CARRY_ON;
	uint64_t last_draw = 0;
	bool dirty = true, typing = false;
	int ours, ino, tries;

	console = "/dev/tty"; /* greetd gives it a text screen of its own */
	if (argc == 2 && !strcmp(argv[1], "--release"))
		return release();
	if (argc < 3 || !argv[1][0] || !desktop_message(&in, argv + 2)) {
		fputs("usage: tenrin-signin-screen <user> <command>...\n", stderr);
		return 2;
	}
	in.user = argv[1];

	signal(SIGTERM, on_signal);
	signal(SIGINT, on_signal);
	signal(SIGHUP, on_signal);
	if (!no_dumps()) {
		say("cannot turn crash dumps off");
		return 1;
	}
	/* The desktop may still be letting go of the screen. */
	for (tries = 0; !screen_open(&screen); tries++) {
		if (tries == 50) {
			say("cannot draw on the screen");
			return 1;
		}
		usleep(100000);
	}
	pics.name = load_png("name.png");
	pics.lock = load_png("lock.png");
	pics.error = load_png("error.png");
	if (screen.tty < 0 || !pics.name.master) {
		say(screen.tty < 0 ? "no text screen of its own" : "a picture is missing");
		screen_close(&screen, false);
		return 1;
	}
	ours = screen_of_ours();
	if (!ours)
		ours = screen_on_show(screen.tty);
	ui_open(&ui, &signin_lines);
	if (screen_on_show(screen.tty) == BETWEEN_VT) {
		struct keys none;

		/* Signing out left the name up on another console. Draw over it,
		 * then come to the front: nothing changes but the box. */
		memset(&none, 0, sizeof none);
		draw_ui(&screen, &ui, &none, &pics);
		screen_blit(&screen);
		ioctl(screen.tty, VT_ACTIVATE, ours);
		ioctl(screen.tty, VT_WAITACTIVE, ours);
	}

	ino = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
	if (ino >= 0)
		inotify_add_watch(ino, "/dev/input", IN_CREATE | IN_ATTRIB);

	tries = 0;
	while (!stop && outcome == CARRY_ON) {
		struct pollfd fds[34];
		int nfds = 0, d;
		uint64_t t = now_ms();

		/* Another text screen is on show: its keys are not ours to take. */
		if (ours && screen_on_show(screen.tty) != ours) {
			if (typing) {
				keys_close(&keys);
				typing = false;
				if (ui.situation != CHECKING)
					ui_wipe_password(&ui);
			}
			poll(NULL, 0, 200);
			tries = 0;
			dirty = true;
			continue;
		}
		if (!typing) {
			typing = keys_open(&keys);
			if (typing) {
				accents_open(&keys, ACCENTS);
			} else {
				keys_close(&keys);
				if (++tries == 50) {
					say("cannot take the keyboard");
					break;
				}
				poll(NULL, 0, 100);
				continue;
			}
		}
		if (keys.shared) {
			say("cannot take a new keyboard");
			break;
		}
		if (in.asked != NOTHING && t - in.since > ANSWER_LIMIT_MS) {
			say("greetd doesn't answer");
			break;
		}
		if (ui.show && t - ui.shown_at >= SHOW_IDLE_MS) {
			ui.show = false;
			dirty = true;
		}
		if (ui.shake || screen_follow(&screen))
			dirty = true;
		if (dirty || t - last_draw > 500) {
			draw_ui(&screen, &ui, &keys, &pics);
			screen_blit(&screen);
			last_draw = t;
			dirty = false;
		}

		for (d = 0; d < keys.event_count; d++)
			fds[nfds++] = (struct pollfd){ .fd = keys.devices[d].fd, .events = POLLIN };
		if (ino >= 0)
			fds[nfds++] = (struct pollfd){ .fd = ino, .events = POLLIN };
		/* Last, so it is easy to find. */
		fds[nfds] = (struct pollfd){ .fd = in.asked == NOTHING ? -1 : in.fd,
					     .events = POLLIN };
		poll(fds, (nfds_t)nfds + 1, 50);

		if (fds[nfds].revents) {
			outcome = signin_answer(&in, &ui);
			dirty = true;
		}
		if (ino >= 0) {
			char buf[4096];
			bool changed = false;
			while (read(ino, buf, sizeof buf) > 0)
				changed = true;
			if (changed)
				keys_scan(&keys);
		}
		if (outcome == CARRY_ON &&
		    keys_read(&keys, &ui, false, in.asked == NOTHING, &dirty)) {
			signin_begin(&in, &ui);
			dirty = true;
		}
		if (ui.go_to) {
			int to = ui.go_to;

			ui.go_to = 0;
			if (ours && to != ours && in.asked == NOTHING) {
				ui_wipe_password(&ui);
				keys_close(&keys); /* give the keys back first */
				typing = false;
				ioctl(screen.tty, VT_ACTIVATE, to);
				poll(NULL, 0, 200);
			}
		}
	}

	ui_wipe_password(&ui);
	if (typing)
		keys_close(&keys);
	if (in.fd >= 0)
		close(in.fd);
	if (outcome == SIGNED_IN) {
		/* The name stays until the desktop takes the screen. */
		draw_name(screen.cr, screen.width, screen.height, &pics.name);
		screen_blit(&screen);
		carry_on_to_desktop();
	}
	screen_close(&screen, outcome == SIGNED_IN);
	return outcome == SIGNED_IN || stop ? 0 : 1;
}
