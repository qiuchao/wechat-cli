package wechat

import (
	"io"
	"os"
	"sync"

	"github.com/eatmoreapple/openwechat"
)

// FileHotReloadStorage implements openwechat.HotReloadStorage using a local JSON file.
type FileHotReloadStorage struct {
	path string
	mu   sync.Mutex
}

var _ openwechat.HotReloadStorage = (*FileHotReloadStorage)(nil)

func NewFileHotReloadStorage(path string) (*FileHotReloadStorage, error) {
	return &FileHotReloadStorage{path: path}, nil
}

func (s *FileHotReloadStorage) Read(p []byte) (n int, err error) {
	s.mu.Lock()
	defer s.mu.Unlock()

	data, err := os.ReadFile(s.path)
	if err != nil {
		if os.IsNotExist(err) {
			return 0, io.EOF
		}
		return 0, err
	}
	if len(data) == 0 {
		return 0, io.EOF
	}
	n = copy(p, data)
	return n, io.EOF
}

func (s *FileHotReloadStorage) Write(p []byte) (n int, err error) {
	s.mu.Lock()
	defer s.mu.Unlock()

	if err := os.WriteFile(s.path, p, 0600); err != nil {
		return 0, err
	}
	return len(p), nil
}
