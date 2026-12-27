.PHONY: check release
check:
	cargo fmt --check
	cargo test --locked --quiet
	cargo clippy --locked --all-targets -- -D warnings

release: check
	cargo build --locked --release
