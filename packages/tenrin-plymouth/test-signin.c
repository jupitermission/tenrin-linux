/* Checks for tenrin-signin-screen that need no screen, keyboard or greetd: a
 * pretend greetd answers it. Run by `make check`. */
#define main signin_main
#include "tenrin-signin-screen.c"
#undef main

static int failed;

static void check(bool ok, const char *what)
{
	if (!ok) {
		fprintf(stderr, "FAIL %s\n", what);
		failed++;
	}
}

static int far; /* the pretend greetd's end */
static struct signin in;
static struct ui ui;

/* What the screen said to greetd. */
static bool heard(const char *want)
{
	char json[MESSAGE_MAX + 1];
	uint32_t length = 0;

	if (!move_all(far, &length, sizeof length, false) || length > MESSAGE_MAX ||
	    !move_all(far, json, length, false))
		return false;
	json[length] = 0;
	if (!strcmp(json, want))
		return true;
	fprintf(stderr, "heard %s\nnot   %s\n", json, want);
	return false;
}

static enum outcome reply(const char *json)
{
	uint32_t length = (uint32_t)strlen(json);

	if (send(far, &length, sizeof length, 0) < 0 || send(far, json, length, 0) < 0)
		return GIVE_UP;
	return signin_answer(&in, &ui);
}

static void type_in(const char *password)
{
	ui_open(&ui, &signin_lines);
	copy(ui.password, sizeof ui.password, password);
	ui.pass_len = (int)strlen(password);
	signin_begin(&in, &ui);
}

#define WHO "{\"type\":\"create_session\",\"username\":\"sam\"}"
#define ASKS "{\"type\":\"auth_message\",\"auth_message_type\":\"secret\",\"auth_message\":\"Password: \"}"
#define INFORMS "{\"type\":\"auth_message\",\"auth_message_type\":\"info\",\"auth_message\":\"%s\"}"
#define NO "{\"type\":\"error\",\"error_type\":\"auth_error\",\"description\":\"pam_authenticate: AUTH_ERR\"}"
#define FORGET "{\"type\":\"cancel_session\"}"
#define YES "{\"type\":\"success\"}"
#define EMPTY "{\"type\":\"post_auth_message_response\"}"

static void talking(void)
{
	char *command[] = { "systemd-cat", "say \"hi\"", NULL };
	const struct timeval wait = { .tv_sec = 2 };
	int pair[2];

	check(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0, "no pretend greetd");
	setsockopt(pair[1], SOL_SOCKET, SO_RCVTIMEO, &wait, sizeof wait);
	far = pair[1];
	in = (struct signin){ .user = "sam", .fd = pair[0] };
	check(desktop_message(&in, command), "no message to start the desktop");

	/* Wrong, with letters JSON writes in its own way */
	type_in("p\"£\\s");
	check(ui.situation == CHECKING && ui.sent == 5, "it isn't checking");
	check(heard(WHO), "it didn't say who");
	check(reply(ASKS) == CARRY_ON, "it gave up at the question");
	check(heard("{\"type\":\"post_auth_message_response\",\"response\":\"p\\\"£\\\\s\"}"),
	      "the password changed on the way");
	check(!ui.pass_len && !ui.password[0] && !ui.password[2], "the password wasn't wiped");
	check(reply(NO) == CARRY_ON && ui.situation == CHECKING, "it gave up on a wrong one");
	check(heard(FORGET), "greetd wasn't told to forget the try");
	check(reply(YES) == CARRY_ON && ui.situation == WRONG && ui.shake, "wrong wasn't said");
	check(in.asked == NOTHING, "it takes no second try");

	/* Locked out for a while */
	type_in("again");
	check(heard(WHO), "the second try didn't start");
	char json[256];
	snprintf(json, sizeof json, INFORMS, "The account is locked due to 3 failed logins.");
	check(reply(json) == CARRY_ON && heard(EMPTY), "a message wasn't answered");
	check(!strcmp(ui.note, "Too many tries. Try again later."), "being locked out wasn't said");
	snprintf(json, sizeof json, INFORMS, "(9 minutes left to unlock)");
	check(reply(json) == CARRY_ON && heard(EMPTY), "a second message wasn't answered");
	check(!strcmp(ui.note, "Too many tries. Wait 9 minutes."), "the wait wasn't said");
	check(reply(NO) == CARRY_ON && heard(FORGET) && reply(YES) == CARRY_ON, "no way back");
	check(ui.note[0] && ui.situation == WRONG, "the wait was forgotten");

	/* Right */
	type_in("right");
	check(!ui.note[0], "an old message stayed");
	check(heard(WHO) && reply(ASKS) == CARRY_ON, "the third try didn't start");
	check(heard("{\"type\":\"post_auth_message_response\",\"response\":\"right\"}"), "not sent");
	check(reply(YES) == CARRY_ON, "it gave up on the right one");
	check(heard("{\"type\":\"start_session\",\"cmd\":[\"systemd-cat\",\"say \\\"hi\\\"\"],\"env\":[]}"),
	      "the desktop wasn't asked for");
	check(reply(YES) == SIGNED_IN, "it didn't sign in");

	/* What it can't do goes to the plain text */
	type_in("x");
	check(heard(WHO) && reply(ASKS) == CARRY_ON, "the fourth try didn't start");
	check(reply(ASKS) == GIVE_UP, "a second question was answered with nothing");
	in.asked = TO_START;
	check(reply("{\"type\":\"auth_message\",\"auth_message_type\":\"visible\",\"auth_message\":\"x\"}") ==
	      GIVE_UP, "a question it can't show was answered");
	in.asked = FOR_DESKTOP;
	check(reply(NO) == GIVE_UP, "a desktop that can't start was missed");
	close(far);
	in.asked = TO_START;
	check(signin_answer(&in, &ui) == GIVE_UP, "greetd going away was missed");

	/* The longest password, every letter written the long way */
	{
		char most[PASS_MAX + 1], out[MESSAGE_MAX];
		size_t at = 0;
		memset(most, '"', PASS_MAX);
		most[PASS_MAX] = 0;
		check(json_add(out, sizeof out, &at, most) && at == PASS_MAX * 2,
		      "a long password doesn't fit");
		at = 0;
		check(!json_add(out, 10, &at, most) && at < 10, "it wrote past the end");
	}
}

/* Every line fits under the box. */
static void widths(void)
{
	const char *lines[] = { signin_lines.ready, signin_lines.checking, signin_lines.wrong,
				signin_lines.not_sent, "Too many tries. Wait 10 minutes.",
				"Too many tries. Try again later." };
	cairo_surface_t *img = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, 10, 10);
	cairo_t *cr = cairo_create(img);
	size_t i;

	for (i = 0; i < sizeof lines / sizeof *lines; i++)
		check(text_width(cr, lines[i], WORDS) + (i > 1 ? 28 : 0) <= COLUMN, lines[i]);
	cairo_destroy(cr);
	cairo_surface_destroy(img);
}

int main(void)
{
	talking();
	widths();
	if (failed)
		return 1;
	puts("tenrin-signin-screen checks passed");
	return 0;
}
