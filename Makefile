WPT ?= ../LuchEngine/resources/wpt
HTML5LIB ?= ../LuchEngine/resources/html5lib-tests/tokenizer

.PHONY: check release sandbox-test gtk-test conformance
check:
	cargo fmt --check
	cargo test --locked --quiet
	cargo clippy --locked --all-targets -- -D warnings
	RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps

release: check
	cargo build --locked --release

sandbox-test: release
	cargo test --locked sandbox_ -- --ignored

gtk-test:
	cargo test --locked --bin openbss window::tests::resize_and_scroll -- --ignored

conformance:
	WPT="$(WPT)" cargo test --locked --test css wpt_specificity_colors -- --ignored
	cargo run --quiet --locked --example html5lib -- "$(HTML5LIB)"
