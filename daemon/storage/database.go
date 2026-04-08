package storage

import (
	"database/sql"
	"os"
	"path/filepath"
	"sync"

	_ "github.com/mattn/go-sqlite3"

	"github.com/qiuchao/wechat-cli/daemon/logger"
)

type DBManager struct {
	dataDir    string
	mainDB     *sql.DB
	accountDBs map[string]*sql.DB
	mu         sync.RWMutex
}

func NewDBManager(dataDir string) (*DBManager, error) {
	if err := os.MkdirAll(dataDir, 0755); err != nil {
		return nil, err
	}
	accountsDir := filepath.Join(dataDir, "accounts")
	if err := os.MkdirAll(accountsDir, 0755); err != nil {
		return nil, err
	}

	mainDBPath := filepath.Join(dataDir, "main.db")
	mainDB, err := sql.Open("sqlite3", mainDBPath+"?_journal_mode=WAL&_busy_timeout=10000&_synchronous=NORMAL")
	if err != nil {
		return nil, err
	}
	mainDB.SetMaxOpenConns(4)
	mainDB.SetMaxIdleConns(2)
	mainDB.SetConnMaxLifetime(0)
	if err := mainDB.Ping(); err != nil {
		mainDB.Close()
		return nil, err
	}
	if err := InitMainDB(mainDB); err != nil {
		mainDB.Close()
		return nil, err
	}

	logger.Info("Main database initialized", "path", mainDBPath)

	return &DBManager{
		dataDir:    dataDir,
		mainDB:     mainDB,
		accountDBs: make(map[string]*sql.DB),
	}, nil
}

func (m *DBManager) MainDB() *sql.DB {
	return m.mainDB
}

func (m *DBManager) DataDir() string {
	return m.dataDir
}

func (m *DBManager) AccountDB(accountID string) (*sql.DB, error) {
	m.mu.RLock()
	db, ok := m.accountDBs[accountID]
	m.mu.RUnlock()
	if ok {
		return db, nil
	}

	m.mu.Lock()
	defer m.mu.Unlock()

	if db, ok := m.accountDBs[accountID]; ok {
		return db, nil
	}

	dbPath := filepath.Join(m.dataDir, "accounts", accountID+".db")
	db, err := sql.Open("sqlite3", dbPath+"?_journal_mode=WAL&_busy_timeout=10000&_synchronous=NORMAL")
	if err != nil {
		return nil, err
	}
	// WAL 模式下允许多连接并发读，写操作通过 SQLite 自身锁保证一致性
	db.SetMaxOpenConns(4)
	db.SetMaxIdleConns(2)
	db.SetConnMaxLifetime(0)
	if err := db.Ping(); err != nil {
		db.Close()
		return nil, err
	}
	if err := InitAccountDB(db); err != nil {
		db.Close()
		return nil, err
	}

	m.accountDBs[accountID] = db
	logger.Info("Account database initialized", "account", accountID, "path", dbPath)
	return db, nil
}

func (m *DBManager) Close() {
	m.mu.Lock()
	defer m.mu.Unlock()

	if m.mainDB != nil {
		m.mainDB.Close()
	}
	for id, db := range m.accountDBs {
		db.Close()
		logger.Debug("Closed account database", "account", id)
	}
}
