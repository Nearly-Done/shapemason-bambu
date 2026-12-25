# Shape Studio plugin for Bambu Lab printers. Needs Rust (rust-toolchain.toml); the web build's
# tests also need Node 22 or later.
SHELL := /bin/bash
CARGO ?= cargo

WASM := target/wasm32-unknown-unknown/web/shapestudio_plugin_bambu.wasm
WEB := target/web

# The tag this build is made from, for its source link (NOTICE.md, "Source"; src/source.rs): the
# tag at HEAD when the tracked files are unchanged, else empty, which gives an untagged
# development build that links the repository itself. Override with SHAPESTUDIO_BAMBU_TAG=<tag>.
SHAPESTUDIO_BAMBU_TAG ?= $(shell git diff --quiet HEAD 2>/dev/null && git describe --tags --exact-match HEAD 2>/dev/null)
export SHAPESTUDIO_BAMBU_TAG

.DEFAULT_GOAL := help
.PHONY: help check fmt lint test build web web/test

help: ## List targets
	@grep -E '^[a-zA-Z/_-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-10s %s\n", $$1, $$2}'

check: lint test web/test ## Everything CI runs

fmt: ## Format the code
	$(CARGO) fmt --all

lint: ## rustfmt check and clippy with warnings as errors, natively and for the web build
	$(CARGO) fmt --all -- --check
	$(CARGO) clippy --all-targets --quiet -- -D warnings
	$(CARGO) clippy -p shapestudio-bambu -p shapestudio-plugin-bambu-web --lib --target wasm32-unknown-unknown --quiet -- -D warnings

test: ## Fixtures, purge, packs and conformance tests
	$(CARGO) test --quiet

build: ## Release build of the plugin
	$(CARGO) build --release --quiet

web: ## The web build in target/web: the plugin wasm, worker.js and the preset packs (spec/web.md)
	$(CARGO) build -p shapestudio-plugin-bambu-web --profile web --target wasm32-unknown-unknown --quiet
	mkdir -p $(WEB)
	cp $(WASM) $(WEB)/shapestudio-plugin-bambu.wasm
	cp web/worker.js $(WEB)/worker.js
	$(CARGO) run --release --quiet --bin shapestudio-bambu-packs -- $(WEB)/presets > /dev/null
	@echo "  wasm $$(wc -c < $(WEB)/shapestudio-plugin-bambu.wasm) bytes, $$(gzip -9c $(WEB)/shapestudio-plugin-bambu.wasm | wc -c) gzipped"

web/test: web ## The web build in a worker over a local server: worker tests, conformance, same answers as native
	node --test 'web/test/*.test.mjs'
	$(CARGO) test --quiet --test web -- --ignored
