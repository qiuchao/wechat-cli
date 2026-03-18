package config

import (
	"os"
	"path/filepath"
	"strings"

	"github.com/BurntSushi/toml"
)

type Config struct {
	Daemon  DaemonConfig  `toml:"daemon"`
	API     APIConfig     `toml:"api"`
	Testing TestingConfig `toml:"testing"`
	Login   LoginConfig   `toml:"login"`
	Media   MediaConfig   `toml:"media"`
}

type DaemonConfig struct {
	DataDir  string `toml:"data_dir"`
	LogLevel string `toml:"log_level"`
}

type APIConfig struct {
	Host string `toml:"host"`
	Port int    `toml:"port"`
}

type TestingConfig struct {
	Enabled         bool   `toml:"enabled"`
	MockQrcode      string `toml:"mock_qrcode"`
	AutoLogin       bool   `toml:"auto_login"`
	DataFile        string `toml:"data_file"`
	MessageInterval int    `toml:"message_interval"`
}

type LoginConfig struct {
	HotLoginEnabled  bool   `toml:"hot_login_enabled"`
	HotStorageFile   string `toml:"hot_storage_file"`
	PushLoginEnabled bool   `toml:"push_login_enabled"`
	DesktopMode      bool   `toml:"desktop_mode"`
}

type MediaConfig struct {
	DownloadDir  string `toml:"download_dir"`
	Concurrency  int    `toml:"concurrency"`
	AutoDownload bool   `toml:"auto_download"`
}

func DefaultConfig() *Config {
	cfg := &Config{
		Daemon: DaemonConfig{
			DataDir:  "~/.wechat-cli",
			LogLevel: "info",
		},
		API: APIConfig{
			Host: "127.0.0.1",
			Port: 8081,
		},
		Testing: TestingConfig{
			Enabled:         false,
			MockQrcode:      "TEST_MODE_QRCODE",
			AutoLogin:       true,
			DataFile:        "daemon/testing/testdata.json",
			MessageInterval: 30,
		},
		Login: LoginConfig{
			HotLoginEnabled:  true,
			HotStorageFile:   "",
			PushLoginEnabled: true,
			DesktopMode:      false,
		},
		Media: MediaConfig{
			DownloadDir:  "~/.wechat-cli/media",
			Concurrency:  3,
			AutoDownload: true,
		},
	}
	cfg.Daemon.DataDir = ExpandPath(cfg.Daemon.DataDir)
	cfg.Login.HotStorageFile = ExpandPath(cfg.Login.HotStorageFile)
	cfg.Media.DownloadDir = ExpandPath(cfg.Media.DownloadDir)
	return cfg
}

func Load(path string) (*Config, error) {
	cfg := DefaultConfig()
	data, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	if err := toml.Unmarshal(data, cfg); err != nil {
		return nil, err
	}
	cfg.Daemon.DataDir = ExpandPath(cfg.Daemon.DataDir)
	cfg.Login.HotStorageFile = ExpandPath(cfg.Login.HotStorageFile)
	cfg.Media.DownloadDir = ExpandPath(cfg.Media.DownloadDir)
	return cfg, nil
}

func ExpandPath(path string) string {
	if strings.HasPrefix(path, "~/") || path == "~" {
		home := homeDir()
		if home != "" {
			if path == "~" {
				return home
			}
			return filepath.Join(home, path[2:])
		}
	}
	return path
}

func homeDir() string {
	return os.Getenv("HOME")
}
