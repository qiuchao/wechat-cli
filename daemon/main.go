package main

import (
	"flag"
	"fmt"
	"os"
	"os/signal"
	"syscall"

	"github.com/qiuchao/wechat-cli/daemon/account"
	"github.com/qiuchao/wechat-cli/daemon/api"
	"github.com/qiuchao/wechat-cli/daemon/config"
	"github.com/qiuchao/wechat-cli/daemon/logger"
	"github.com/qiuchao/wechat-cli/daemon/storage"
)

func main() {
	configPath := flag.String("config", "", "path to config file")
	flag.Parse()

	cfg, err := loadConfig(*configPath)
	if err != nil {
		fmt.Fprintf(os.Stderr, "Failed to load config: %v\n", err)
		os.Exit(1)
	}

	logger.SetLevel(cfg.Daemon.LogLevel)

	db, err := storage.NewDBManager(cfg.Daemon.DataDir)
	if err != nil {
		logger.Error("Failed to initialize database", "err", err)
		os.Exit(1)
	}
	defer db.Close()

	accountMgr := account.NewManager(db, cfg)

	handler := api.NewHandler(accountMgr, db, cfg)
	server := api.NewServer(handler)

	accountMgr.SetServer(server)

	if err := server.Start(cfg.API.Host, cfg.API.Port); err != nil {
		logger.Error("Failed to start API server", "err", err)
		os.Exit(1)
	}

	accountMgr.RestoreAccounts()

	printBanner(cfg)

	sigCh := make(chan os.Signal, 1)
	signal.Notify(sigCh, syscall.SIGINT, syscall.SIGTERM)
	sig := <-sigCh
	logger.Info("Received signal, shutting down gracefully", "signal", sig)

	logger.Info("Shutting down account manager...")
	accountMgr.Shutdown()
	logger.Info("Account manager shut down, stopping API server...")
	server.Stop()
	logger.Info("API server stopped")
	logger.Info("Daemon stopped successfully")
}

func loadConfig(path string) (*config.Config, error) {
	if path != "" {
		return config.Load(path)
	}

	candidates := []string{"config.prod.toml", "config.toml", "config.test.toml", "config.example.toml"}
	for _, c := range candidates {
		if _, err := os.Stat(c); err == nil {
			logger.Info("Using config file", "path", c)
			return config.Load(c)
		}
	}

	logger.Warn("No config file found, using defaults")
	return config.DefaultConfig(), nil
}

func printBanner(cfg *config.Config) {
	fmt.Println("╔══════════════════════════════════════╗")
	fmt.Println("║       WeChat CLI Daemon v0.2.0       ║")
	fmt.Println("╚══════════════════════════════════════╝")
	fmt.Printf("  API server: %s:%d\n", cfg.API.Host, cfg.API.Port)
	fmt.Printf("  Data dir:   %s\n", cfg.Daemon.DataDir)
	if cfg.Testing.Enabled {
		fmt.Println("  Mode:       TEST MODE (MockBot)")
	} else {
		fmt.Println("  Mode:       Production (openwechat)")
		if cfg.Login.DesktopMode {
			fmt.Println("  Desktop:    enabled")
		}
		if cfg.Login.HotLoginEnabled {
			fmt.Println("  HotLogin:   enabled")
		}
		if cfg.Login.PushLoginEnabled {
			fmt.Println("  PushLogin:  enabled")
		}
		if cfg.Media.AutoDownload {
			fmt.Printf("  Media:      auto-download (concurrency=%d)\n", cfg.Media.Concurrency)
		}
	}
	fmt.Println()
	logger.Info("Daemon started, press Ctrl+C to stop")
}
