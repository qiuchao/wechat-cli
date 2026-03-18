.PHONY: build build-daemon build-tui clean run-daemon run-tui fmt test deploy-prod

PROD_DIR := $(HOME)/Applications/wechat-cli

build: build-daemon build-tui

build-daemon:
	@echo "Building daemon..."
	@mkdir -p bin
	cd daemon && CGO_ENABLED=1 go build -tags "fts5" -ldflags="-s -w" -o ../bin/wechat-daemon .
	@codesign --sign - bin/wechat-daemon 2>/dev/null || true

build-tui:
	@echo "Building TUI..."
	@mkdir -p bin
	cd tui && cargo build --release
	@cp -f tui/target/release/wechat-tui bin/
	@codesign --sign - bin/wechat-tui 2>/dev/null || true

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

# 部署生产环境到 ~/wechat-cli/
# 编译 + 复制二进制 + 生成配置文件
deploy-prod: build
	@echo "Deploying to $(PROD_DIR)..."
	@mkdir -p $(PROD_DIR)
	@cp -f bin/wechat-daemon $(PROD_DIR)/wechat-daemon
	@cp -f bin/wechat-tui    $(PROD_DIR)/wechat-tui
	@if [ ! -f $(PROD_DIR)/config.toml ]; then \
		cp config.prod.toml $(PROD_DIR)/config.toml; \
		echo "  Created $(PROD_DIR)/config.toml"; \
	else \
		echo "  $(PROD_DIR)/config.toml already exists, skipping (use 'make deploy-prod-force' to overwrite)"; \
	fi
	@if [ ! -f $(PROD_DIR)/tui.toml ]; then \
		cp tui.prod.toml $(PROD_DIR)/tui.toml; \
		echo "  Created $(PROD_DIR)/tui.toml"; \
	else \
		echo "  $(PROD_DIR)/tui.toml already exists, skipping"; \
	fi
	@echo "Done. Start daemon: cd $(PROD_DIR) && nohup ./wechat-daemon > wechat-daemon.log 2>&1 &"
	@echo "      Start TUI:    cd $(PROD_DIR) && ./wechat-tui"

deploy-prod-force: build
	@echo "Force deploying to $(PROD_DIR)..."
	@mkdir -p $(PROD_DIR)
	@cp -f bin/wechat-daemon  $(PROD_DIR)/wechat-daemon
	@cp -f bin/wechat-tui     $(PROD_DIR)/wechat-tui
	@cp config.prod.toml      $(PROD_DIR)/config.toml
	@cp tui.prod.toml         $(PROD_DIR)/tui.toml
	@echo "Done."
