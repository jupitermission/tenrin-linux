# Builds Tenrin's single start-up/unlock program, desktop fade & shutdown screen,
# sign-in screen, and their pictures.
# Pictures are made from the identity files and the Lucide icons, never redrawn: four
# times the size a 1080-line screen needs, so they stay sharp on any screen.

CC ?= gcc
CFLAGS ?= -O2 -g
PKG_CFLAGS := $(shell pkg-config --cflags cairo pangocairo xkbcommon fontconfig)
PKG_LIBS := $(shell pkg-config --libs cairo pangocairo xkbcommon fontconfig)
DRM_CFLAGS := $(shell pkg-config --cflags libdrm)
DRM_LIBS := $(shell pkg-config --libs libdrm)

COVER_CFLAGS := $(shell pkg-config --cflags cairo wayland-client)
COVER_LIBS := $(shell pkg-config --libs cairo wayland-client)
HARDEN := -fstack-protector-strong
WARN := -std=c11 -Wall -Wextra -Werror

# How programs talk to the desktop: installed files, turned into code as built.
PROTOCOLS := $(shell pkg-config --variable=pkgdatadir wayland-protocols)
WLR_PROTOCOLS ?= $(shell pkg-config --variable=pkgdatadir wlr-protocols)
MADE := made

PREFIX ?= /usr
DESTDIR ?=

ASSETS := assets
EMBLEM := ../../assets/identity/orbital-contours-reduced.svg
NAME := ../../assets/identity/tenrin-name-tagline-orange.svg
LOCK := ../../assets/icons/lucide/lock.svg
ERROR := ../../assets/icons/lucide/circle-exclamation-point.svg

.PHONY: all check clean install pictures

all: tenrin-unlock tenrin-cover tenrin-signin-screen pictures

tenrin-unlock: tenrin-unlock.c drm-display.h password.h start-up.h
	$(CC) $(CFLAGS) $(WARN) $(HARDEN) -Wno-unused-function $(PKG_CFLAGS) $(DRM_CFLAGS) $(LDFLAGS) \
		-Wl,-z,relro,-z,now -o $@ $< $(PKG_LIBS) $(DRM_LIBS) -lm

# It shares the drawing, but has no start-up cover to draw.
tenrin-signin-screen: tenrin-signin-screen.c greetd.h password.h start-up.h
	$(CC) $(CFLAGS) $(WARN) $(HARDEN) -Wno-unused-function $(PKG_CFLAGS) $(LDFLAGS) \
		-Wl,-z,relro,-z,now -o $@ $< $(PKG_LIBS) -lm

test-signin: test-signin.c tenrin-signin-screen.c greetd.h password.h start-up.h
	$(CC) $(CFLAGS) $(WARN) $(HARDEN) -Wno-unused-function $(PKG_CFLAGS) $(LDFLAGS) -o $@ $< $(PKG_LIBS) -lm

test-unlock: test-unlock.c tenrin-unlock.c drm-display.h password.h start-up.h
	$(CC) $(CFLAGS) $(WARN) $(HARDEN) -Wno-unused-function $(PKG_CFLAGS) $(DRM_CFLAGS) $(LDFLAGS) -o $@ $< $(PKG_LIBS) $(DRM_LIBS) -lm

check: test-unlock test-signin pictures
	./test-unlock
	./test-signin

$(MADE):
	mkdir -p $(MADE)

$(MADE)/viewporter.h $(MADE)/viewporter.c: XML := $(PROTOCOLS)/stable/viewporter/viewporter.xml
$(MADE)/xdg-shell.c: XML := $(PROTOCOLS)/stable/xdg-shell/xdg-shell.xml
$(MADE)/wlr-layer-shell.h $(MADE)/wlr-layer-shell.c: XML := $(WLR_PROTOCOLS)/unstable/wlr-layer-shell-unstable-v1.xml

$(MADE)/%.h: | $(MADE)
	wayland-scanner client-header $(XML) $@

$(MADE)/%.c: | $(MADE)
	wayland-scanner private-code $(XML) $@

COVER_CODE := $(MADE)/viewporter.c $(MADE)/wlr-layer-shell.c $(MADE)/xdg-shell.c

tenrin-cover: tenrin-cover.c start-up.h $(COVER_CODE) $(MADE)/viewporter.h $(MADE)/wlr-layer-shell.h
	$(CC) $(CFLAGS) $(WARN) $(HARDEN) -I$(MADE) $(COVER_CFLAGS) $(LDFLAGS) \
		-Wl,-z,relro,-z,now -o $@ $< $(COVER_CODE) $(COVER_LIBS) -lm

PICTURES := emblem.png name.png lock.png error.png

pictures: $(addprefix $(ASSETS)/,$(PICTURES))

$(ASSETS):
	mkdir -p $(ASSETS)

$(ASSETS)/emblem.png: $(EMBLEM) | $(ASSETS)
	rsvg-convert -w 704 -h 704 -o $@ $<

$(ASSETS)/name.png: $(NAME) | $(ASSETS)
	rsvg-convert -w 1600 -o $@ $<

$(ASSETS)/lock.png: $(LOCK) | $(ASSETS)
	rsvg-convert -w 80 -h 80 -o $@ $<

$(ASSETS)/error.png: $(ERROR) | $(ASSETS)
	rsvg-convert -w 80 -h 80 -o $@ $<

install: all
	install -Dm755 tenrin-unlock $(DESTDIR)$(PREFIX)/lib/tenrin/tenrin-unlock
	install -Dm644 tenrin-unlock.service $(DESTDIR)$(PREFIX)/lib/systemd/system/tenrin-unlock.service
	install -Dm755 tenrin-cover $(DESTDIR)$(PREFIX)/lib/tenrin/tenrin-cover
	install -Dm755 tenrin-leave-stopped $(DESTDIR)$(PREFIX)/lib/tenrin/tenrin-leave-stopped
	install -Dm755 tenrin-signin-screen $(DESTDIR)$(PREFIX)/lib/tenrin/tenrin-signin-screen
	install -Dm644 tenrin-leave@.service $(DESTDIR)$(PREFIX)/lib/systemd/system/tenrin-leave@.service
	install -Dm644 tenrin-between@.service $(DESTDIR)$(PREFIX)/lib/systemd/system/tenrin-between@.service
	install -Dm644 50-tenrin-between.rules $(DESTDIR)$(PREFIX)/share/polkit-1/rules.d/50-tenrin-between.rules
	install -Dm755 tenrin-leave-hold $(DESTDIR)$(PREFIX)/lib/tenrin/tenrin-leave-hold
	install -Dm644 tenrin-leave-hold.service $(DESTDIR)$(PREFIX)/lib/systemd/system/tenrin-leave-hold.service
	for unit in greetd.service user@.service session-.scope; do \
		install -Dm644 tenrin-leave-order.conf \
			$(DESTDIR)$(PREFIX)/lib/systemd/system/$$unit.d/20-tenrin-leave.conf; \
	done
	for how in poweroff reboot; do \
		install -d $(DESTDIR)$(PREFIX)/lib/systemd/system/$$how.target.wants; \
		ln -sf ../tenrin-leave@.service \
			$(DESTDIR)$(PREFIX)/lib/systemd/system/$$how.target.wants/tenrin-leave@$$how.service; \
	done
	install -Dm644 console-skip.conf \
		$(DESTDIR)$(PREFIX)/lib/systemd/system/systemd-ask-password-console.service.d/tenrin-unlock.conf
	install -Dm644 console-skip.conf \
		$(DESTDIR)$(PREFIX)/lib/systemd/system/systemd-ask-password-console.path.d/tenrin-unlock.conf
	install -Dm755 mkinitcpio-tenrin-unlock $(DESTDIR)$(PREFIX)/lib/initcpio/install/tenrin-unlock
	install -Dm644 tenrin-unlock-rebuild.hook \
		$(DESTDIR)$(PREFIX)/share/libalpm/hooks/tenrin-unlock-rebuild.hook
	for picture in $(PICTURES); do \
		install -Dm644 $(ASSETS)/$$picture $(DESTDIR)$(PREFIX)/share/tenrin/unlock/$$picture || exit 1; \
	done

clean:
	rm -f tenrin-unlock tenrin-cover tenrin-signin-screen test-unlock test-signin
	rm -rf $(ASSETS) $(MADE)
