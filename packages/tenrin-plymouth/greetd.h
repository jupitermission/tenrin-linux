/* Talking to greetd, which checks the password and starts the desktop. Each
 * message is its length, as a number of four bytes, then a line of JSON
 * (greetd-ipc(7)). Only what a sign-in screen needs is here.
 */

#ifndef TENRIN_GREETD_H
#define TENRIN_GREETD_H

#include <poll.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/un.h>
#include <unistd.h>

/* Room for the longest password with every letter written the long way. */
#define MESSAGE_MAX 4096

enum answer { GONE, DONE, SECRET, SHOWN, INFO, REFUSED, FAILED };

/* Add text as JSON has it. False if there is no room for all of it. */
static bool json_add(char *out, size_t size, size_t *at, const char *text)
{
	for (; *text; text++) {
		unsigned char c = (unsigned char)*text;
		char made[8];
		int n;

		if (c == '"' || c == '\\')
			n = snprintf(made, sizeof made, "\\%c", c);
		else if (c < 32)
			n = snprintf(made, sizeof made, "\\u%04x", c);
		else
			n = snprintf(made, sizeof made, "%c", c);
		if (*at + (size_t)n >= size)
			return false;
		memcpy(out + *at, made, (size_t)n + 1);
		*at += (size_t)n;
		explicit_bzero(made, sizeof made);
	}
	return true;
}

/* The value of a key that holds text. Good enough for greetd's own answers,
 * which are flat; a letter written the long way becomes '?'. */
static bool json_text(const char *json, const char *key, char *out, size_t size)
{
	char find[64];
	const char *p;
	size_t n = 0;

	snprintf(find, sizeof find, "\"%s\":\"", key);
	p = strstr(json, find);
	if (!p || !size)
		return false;
	for (p += strlen(find); *p && *p != '"'; p++) {
		char c = *p;

		if (c == '\\') {
			if (!*++p)
				break;
			c = *p;
			if (c == 'n' || c == 't' || c == 'r') {
				c = ' ';
			} else if (c == 'u') {
				int i;
				for (i = 0; i < 4 && p[1]; i++)
					p++;
				c = '?';
			}
		}
		if (n + 1 < size)
			out[n++] = c;
	}
	out[n] = 0;
	return *p == '"';
}

static enum answer greetd_answer(const char *json, char *text, size_t size)
{
	char type[32], kind[32];

	text[0] = 0;
	if (!json_text(json, "type", type, sizeof type))
		return FAILED;
	if (!strcmp(type, "success"))
		return DONE;
	if (!strcmp(type, "error")) {
		json_text(json, "description", text, size);
		return json_text(json, "error_type", kind, sizeof kind) &&
				       !strcmp(kind, "auth_error") ? REFUSED : FAILED;
	}
	if (strcmp(type, "auth_message") ||
	    !json_text(json, "auth_message_type", kind, sizeof kind))
		return FAILED;
	json_text(json, "auth_message", text, size);
	if (!strcmp(kind, "secret"))
		return SECRET;
	return strcmp(kind, "visible") ? INFO : SHOWN;
}

static int greetd_open(void)
{
	const struct timeval wait = { .tv_sec = 5 };
	const char *path = getenv("GREETD_SOCK");
	struct sockaddr_un addr = { .sun_family = AF_UNIX };
	int fd;

	if (!path || strlen(path) >= sizeof addr.sun_path)
		return -1;
	strcpy(addr.sun_path, path);
	fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
	if (fd < 0)
		return -1;
	/* A message that stops halfway must not freeze the screen. */
	setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &wait, sizeof wait);
	setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &wait, sizeof wait);
	if (connect(fd, (struct sockaddr *)&addr, sizeof addr) < 0) {
		close(fd);
		return -1;
	}
	return fd;
}

static bool move_all(int fd, void *data, size_t size, bool out)
{
	char *p = data;

	while (size) {
		ssize_t n = out ? send(fd, p, size, MSG_NOSIGNAL) : recv(fd, p, size, 0);
		if (n <= 0)
			return false;
		p += n;
		size -= (size_t)n;
	}
	return true;
}

/* before, then text as JSON (if there is any), then after. */
static bool greetd_send(int fd, const char *before, const char *text, const char *after)
{
	char out[sizeof(uint32_t) + MESSAGE_MAX];
	char *json = out + sizeof(uint32_t);
	size_t at = strlen(before);
	uint32_t length;
	bool sent = false;

	memcpy(json, before, at + 1);
	if ((!text || json_add(json, MESSAGE_MAX, &at, text)) &&
	    at + strlen(after) < MESSAGE_MAX) {
		memcpy(json + at, after, strlen(after) + 1);
		at += strlen(after);
		length = (uint32_t)at;
		memcpy(out, &length, sizeof length);
		/* All at once, so greetd never has half a message to wait for. */
		sent = move_all(fd, out, sizeof length + at, true);
	}
	explicit_bzero(out, sizeof out);
	return sent;
}

static enum answer greetd_read(int fd, char *text, size_t size)
{
	char json[MESSAGE_MAX + 1];
	uint32_t length;

	text[0] = 0;
	if (!move_all(fd, &length, sizeof length, false) || length > MESSAGE_MAX ||
	    !move_all(fd, json, length, false))
		return GONE;
	json[length] = 0;
	return greetd_answer(json, text, size);
}

#endif
