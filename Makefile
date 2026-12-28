# Day-to-day targets, the same gate CI runs (.github/workflows/ci.yml):
# `make ci` runs all of it locally. `make pre-publish` and `make publish`
# release the `tuity` crate.
.PHONY: build test lint fmt check doc examples gallery features msrv package windows ci publish-checks pre-publish publish clean

# The features CI builds with: `testing` for the headless windows,
# `event-stream` for the async input stream, and `syntax` for the Markdown
# renderer with code highlighting, which turns `markdown` on.
FEATURES := tuity/testing,tuity/event-stream,tuity/syntax

# The oldest Rust the crate promises to build on, its `rust-version`.
MSRV := 1.88

# The workspace version, which `make publish` publishes and tags.
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)

build:
	cargo build -p tuity

test:
	cargo test --workspace --features $(FEATURES)

lint:
	cargo clippy --workspace --all-targets --features $(FEATURES) -- -D warnings

fmt:
	cargo fmt --all

check:
	cargo fmt --all --check
	$(MAKE) lint

doc:
	RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --features $(FEATURES)

examples:
	cargo build -p tuity --examples --features $(FEATURES)

# Draws the README's pictures again.
gallery:
	cargo run -p tuity --example gallery --features testing,syntax -- docs/images

# The crate with fewer features than CI's: none, and Markdown without
# highlighting, so code a feature leaves in or out still compiles.
features:
	cargo clippy -p tuity --all-targets -- -D warnings
	cargo clippy -p tuity --all-targets --features testing,markdown -- -D warnings
	cargo test -p tuity --features testing,markdown

msrv:
	cargo +$(MSRV) check -p tuity --all-targets --features $(FEATURES)

# The crate packaged and built from the package alone, so a file missing from
# `include` fails here. Works on uncommitted changes too.
package:
	cargo package -p tuity --all-features --allow-dirty

# Lints the code built only on Windows, from any system.
windows:
	rustup target add x86_64-pc-windows-gnu
	cargo clippy -p tuity --all-targets --target x86_64-pc-windows-gnu --features $(FEATURES) -- -D warnings

ci: check test examples doc features msrv package windows

# Where `pre-publish` records the commit it passed on. The tree must be clean
# to get there, so the commit names exactly what was checked.
PRE_PUBLISH_PASSED := target/pre-publish-passed

# What both `pre-publish` and `publish` check first: no uncommitted changes,
# a version not tagged yet, and a changelog section for it.
publish-checks:
	@test -z "$$(git status --porcelain)" || { echo "Commit or stash your changes first."; exit 1; }
	@! git rev-parse -q --verify "refs/tags/v$(VERSION)" >/dev/null || { echo "Tag v$(VERSION) exists: bump the version first."; exit 1; }
	@grep -q '^## \[$(VERSION)\] - ' CHANGELOG.md || { echo "CHANGELOG.md has no dated section for $(VERSION)."; exit 1; }

# Everything short of publishing: the CI gate, then the crate packaged and
# built as crates.io would, without uploading.
pre-publish: publish-checks
	$(MAKE) ci
	cargo publish -p tuity --dry-run
	git rev-parse HEAD > $(PRE_PUBLISH_PASSED)
	@echo "Dry run passed: tuity $(VERSION) is ready to publish; nothing was uploaded."

# Publishes tuity to crates.io and tags the release, after the checks and a
# yes. The checks are skipped when `pre-publish` already passed on this
# commit. `cargo publish` packages and verifies the crate itself before
# uploading. A published version can be yanked but never deleted.
publish: publish-checks
	@if [ "$$(cat $(PRE_PUBLISH_PASSED) 2>/dev/null)" = "$$(git rev-parse HEAD)" ]; then \
		echo "pre-publish passed on this commit: skipping the checks."; \
	else \
		$(MAKE) ci; \
	fi
	@read -p "Publish tuity $(VERSION) to crates.io? [y/N] " answer && [ "$$answer" = y ]
	cargo publish -p tuity
	git tag -a "v$(VERSION)" -m "tuity $(VERSION)"
	git push origin "v$(VERSION)"

clean:
	cargo clean
