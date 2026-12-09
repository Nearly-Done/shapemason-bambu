# ShapeSetter plugin for Bambu Lab printers. Needs Rust (rust-toolchain.toml) and the
# protocol repo beside this one (../shapesetter-plugin-protocol) for the conformance test.
SHELL := /bin/bash
CARGO ?= cargo

.DEFAULT_GOAL := help
.PHONY: help check fmt lint test build

help: ## List targets
	@grep -E '^[a-zA-Z/_-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-10s %s\n", $$1, $$2}'

check: lint test ## Everything CI runs

fmt: ## Format the code
	$(CARGO) fmt --all

lint: ## rustfmt check and clippy with warnings as errors
	$(CARGO) fmt --all -- --check
	$(CARGO) clippy --all-targets --quiet -- -D warnings

test: ## Fixtures, purge and conformance tests
	$(CARGO) test --quiet

build: ## Release build of the plugin
	$(CARGO) build --release --quiet
