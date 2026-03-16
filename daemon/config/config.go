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

func DefaultConfig() *Config {
	return &Config{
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
	}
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
