package wechat

import (
	"bytes"
	"database/sql"
	"io"
	"sync"

	"github.com/eatmoreapple/openwechat"
	"github.com/qiuchao/wechat-cli/daemon/logger"
)

// DBHotReloadStorage implements openwechat.HotReloadStorage backed by main.db.
// All accounts' session data lives in a single hot_reload_storage table.
//
// openwechat calls Read multiple times via json.Decoder (512-byte buffer),
// so we lazily load data into a bytes.Reader and serve subsequent reads from it.
type DBHotReloadStorage struct {
	db        *sql.DB
	accountID string
	mu        sync.Mutex
	reader    *bytes.Reader
}

var _ openwechat.HotReloadStorage = (*DBHotReloadStorage)(nil)

func NewDBHotReloadStorage(db *sql.DB, accountID string) *DBHotReloadStorage {
	logger.Info("[HotStorage] created", "account", accountID)
	return &DBHotReloadStorage{db: db, accountID: accountID}
}

// HasData checks if there is stored session data for this account.
func (s *DBHotReloadStorage) HasData() bool {
	var count int
	err := s.db.QueryRow(
		`SELECT COUNT(*) FROM hot_reload_storage WHERE account_id = ? AND data IS NOT NULL AND length(data) > 0`,
		s.accountID,
	).Scan(&count)
	if err != nil {
		return false
	}
	return count > 0
}

func (s *DBHotReloadStorage) Read(p []byte) (n int, err error) {
	s.mu.Lock()
	defer s.mu.Unlock()

	if s.reader == nil {
		var data []byte
		err = s.db.QueryRow(
			`SELECT data FROM hot_reload_storage WHERE account_id = ?`, s.accountID,
		).Scan(&data)
		if err != nil || len(data) == 0 {
			logger.Info("[HotStorage] Read: no stored data found", "account", s.accountID, "dbErr", err)
			return 0, io.EOF
		}
		logger.Info("[HotStorage] Read: loaded data from DB", "account", s.accountID, "dataLen", len(data))
		s.reader = bytes.NewReader(data)
	}
	return s.reader.Read(p)
}

func (s *DBHotReloadStorage) Write(p []byte) (n int, err error) {
	s.mu.Lock()
	defer s.mu.Unlock()

	s.reader = nil

	_, err = s.db.Exec(
		`INSERT OR REPLACE INTO hot_reload_storage (account_id, data, updated_at) VALUES (?, ?, CURRENT_TIMESTAMP)`,
		s.accountID, p,
	)
	if err != nil {
		logger.Error("[HotStorage] Write: failed to save", "account", s.accountID, "err", err)
		return 0, err
	}
	logger.Info("[HotStorage] Write: saved successfully", "account", s.accountID, "dataLen", len(p))
	return len(p), nil
}
