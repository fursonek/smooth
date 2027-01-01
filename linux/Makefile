SHELL := /bin/bash
ifneq ($(wildcard .dev/cargo/bin/cargo),)
export CARGO_HOME := $(CURDIR)/.dev/cargo
export RUSTUP_HOME := $(CURDIR)/.dev/rustup
export PATH := $(CARGO_HOME)/bin:$(PATH)
endif
export CARGO_TARGET_DIR := $(CURDIR)/target
GI_COMPILER := $(firstword $(wildcard .dev/gi/usr/lib/*/glib-2.0/gi-compile-repository) $(shell command -v gi-compile-repository || command -v $$(gcc -dumpmachine)-gi-compile-repository))
.PHONY: debug package test render deb
debug:
	cargo build --locked
	$(GI_COMPILER) Smooth-1.0.gir -o target/debug/Smooth-1.0.typelib
package:
	cargo build --release --locked
	mkdir -p target/package
	$(CC) $(CPPFLAGS) $(CFLAGS) -Os -Wall -Wextra src/guard.c $(LDFLAGS) -o target/package/smooth-guard
	$(GI_COMPILER) Smooth-1.0.gir -o target/package/Smooth-1.0.typelib
	cp -r extension/. target/package/
	@if test -x .dev/071/ocr/usr/bin/tesseract; then \
	  mkdir -p target/package/ocr; \
	  cp .dev/071/ocr/usr/{bin/tesseract,share/tesseract-ocr/5/tessdata/eng.traineddata} target/package/ocr/; \
	  for p in tesseract-ocr tesseract-ocr-eng; do cp .dev/071/ocr/usr/share/doc/$$p/copyright target/package/ocr/$$p.copyright; done; \
	fi
	cp target/release/{smoothd,libsmooth_motion_gi.so} smooth target/package/
	touch target/package/.smooth-linux
deb: package
	./scripts/build-deb.sh
test: debug
	cargo test --locked
	cargo test --locked --manifest-path ../Cargo.toml -p smooth-core -p smooth-motion -p smooth-shapes
render: debug
	tests/headless
