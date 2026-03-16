.PHONY: build build-daemon build-tui clean run-daemon run-tui fmt test

build: build-daemon build-tui

build-daemon:
	@echo "Building daemon..."
	@mkdir -p bin
	cd daemon && CGO_ENABLED=1 go build -tags "fts5" -ldflags="-s -w" -o ../bin/wechat-daemon .

build-tui:
	@echo "Building TUI..."
	@mkdir -p bin
	cd tui && cargo build --release
	@cp -f tui/target/release/wechat-tui bin/

clean:
	rm -rf bin/
	cd daemon && go clean
	cd tui && cargo clean

run-daemon: build-daemon
	./bin/wechat-daemon

run-daemon-test: build-daemon
	./bin/wechat-daemon --config config.test.toml

run-tui: build-tui
	./bin/wechat-tui

fmt:
	cd daemon && go fmt ./...
	cd tui && cargo fmt

test:
	cd daemon && go test ./...
	cd tui && cargo test
