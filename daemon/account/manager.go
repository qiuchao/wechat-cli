package account

import (
	"database/sql"
	"fmt"
	"os"
	"path/filepath"
	"sync"
	"time"

	"github.com/qiuchao/wechat-cli/daemon/config"
	"github.com/qiuchao/wechat-cli/daemon/logger"
	"github.com/qiuchao/wechat-cli/daemon/storage"
	testmode "github.com/qiuchao/wechat-cli/daemon/testing"
)

type BroadcastServer interface {
	BroadcastEvent(method string, params interface{})
}

type AccountInfo struct {
	ID       string `json:"id"`
	Name     string `json:"name"`
	Nickname string `json:"nickname"`
	Status   string `json:"status"`
	WxID     string `json:"wxid"`
}

type AccountContext struct {
	ID        string
	Name      string
	Nickname  string
	WxID      string
	Status    string
	Bot       BotInterface
	simulator *testmode.MessageSimulator
}

type Manager struct {
	db       *storage.DBManager
	cfg      *config.Config
	accounts map[string]*AccountContext
	mu       sync.RWMutex
	server   BroadcastServer
}

func NewManager(db *storage.DBManager, cfg *config.Config) *Manager {
	return &Manager{
		db:       db,
		cfg:      cfg,
		accounts: make(map[string]*AccountContext),
	}
}

func (m *Manager) SetServer(s BroadcastServer) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.server = s
}


// migrateToFixedAccountID 将旧的时间戳格式账号（acc_<timestamp>）迁移到固定 ID acc_test。
// 只在测试模式下执行，保证历史数据在升级后不丢失。
func (m *Manager) migrateToFixedAccountID() {
	const fixedID = "acc_test"

	// 查出所有非 acc_test 的旧时间戳账号
	rows, err := m.db.MainDB().Query(
		`SELECT id, name, nickname, wxid FROM accounts WHERE id != ? AND id LIKE 'acc_%'`, fixedID,
	)
	if err != nil {
		return
	}
	var oldAccounts []struct{ id, name, nickname, wxid string }
	for rows.Next() {
		var a struct{ id, name, nickname, wxid string }
		if err := rows.Scan(&a.id, &a.name, &a.nickname, &a.wxid); err == nil {
			oldAccounts = append(oldAccounts, a)
		}
	}
	rows.Close()

	if len(oldAccounts) == 0 {
		return
	}

	// 检查 acc_test 是否已存在
	var existingCount int
	_ = m.db.MainDB().QueryRow(`SELECT COUNT(*) FROM accounts WHERE id = ?`, fixedID).Scan(&existingCount)

	dataDir := m.db.DataDir()
	accountsDir := filepath.Join(dataDir, "accounts")

	for _, old := range oldAccounts {
		oldDBPath := filepath.Join(accountsDir, old.id+".db")

		if existingCount == 0 {
			// 把旧文件重命名为 acc_test.db
			newDBPath := filepath.Join(accountsDir, fixedID+".db")
			if _, err := os.Stat(oldDBPath); err == nil {
				if err := os.Rename(oldDBPath, newDBPath); err == nil {
					// 顺带重命名 wal/shm
					_ = os.Rename(oldDBPath+"-wal", newDBPath+"-wal")
					_ = os.Rename(oldDBPath+"-shm", newDBPath+"-shm")
					logger.Info("Migrated account db", "from", old.id, "to", fixedID)
				}
			}
			// 在 main.db 里插入 acc_test 记录
			_, _ = m.db.MainDB().Exec(
				`INSERT OR IGNORE INTO accounts (id, name, nickname, wxid, status, created_at) VALUES (?, ?, ?, ?, 'online', ?)`,
				fixedID, old.name, old.nickname, old.wxid, time.Now().Format(time.RFC3339),
			)
			existingCount = 1
		} else {
			// acc_test 已存在，旧数据库直接丢弃（内容只是测试种子数据，用户真实数据在acc_test里）
			_ = os.Remove(oldDBPath)
			_ = os.Remove(oldDBPath + "-wal")
			_ = os.Remove(oldDBPath + "-shm")
		}

		// 删除旧的 main.db 记录
		_, _ = m.db.MainDB().Exec(`DELETE FROM accounts WHERE id = ?`, old.id)
		logger.Info("Removed old account record", "id", old.id)

	}
}

// RestoreAccounts 在测试模式下恢复 main.db 里已有的账号，
// 确保账号数据库里有测试数据并启动消息模拟器。
func (m *Manager) RestoreAccounts() {
	if !m.cfg.Testing.Enabled {
		return
	}

	// 将旧的时间戳账号 ID 迁移到固定的 acc_test
	m.migrateToFixedAccountID()

	rows, err := m.db.MainDB().Query(
		`SELECT id, name, nickname, wxid FROM accounts WHERE status != 'offline'`,
	)
	if err != nil {
		logger.Error("RestoreAccounts: query failed", "err", err)
		return
	}
	defer rows.Close()

	td, err := testmode.LoadTestData(m.cfg.Testing.DataFile)
	if err != nil {
		logger.Error("RestoreAccounts: load test data failed", "err", err)
		return
	}

	for rows.Next() {
		var id, name, nickname, wxid string
		if err := rows.Scan(&id, &name, &nickname, &wxid); err != nil {
			continue
		}

		accDB, err := m.db.AccountDB(id)
		if err != nil {
			logger.Error("RestoreAccounts: open account db", "id", id, "err", err)
			continue
		}

		// 检查是否为空库（contacts 为空则认为数据未初始化）
		var cnt int
		_ = accDB.QueryRow(`SELECT COUNT(*) FROM contacts`).Scan(&cnt)
		if cnt == 0 {
			logger.Info("RestoreAccounts: inserting test data", "account", id)
			if err := m.insertTestData(accDB, td); err != nil {
				logger.Error("RestoreAccounts: insert test data", "err", err)
				continue
			}
		}

		// 更新状态为 online
		_, _ = m.db.MainDB().Exec(
			`UPDATE accounts SET status = 'online' WHERE id = ?`, id,
		)

		ctx := &AccountContext{
			ID:       id,
			Name:     name,
			Nickname: nickname,
			WxID:     wxid,
			Status:   "online",
			Bot:      testmode.NewMockBot(&m.cfg.Testing),
		}

		interval := time.Duration(m.cfg.Testing.MessageInterval) * time.Second
		if interval <= 0 {
			interval = 30 * time.Second
		}

		m.mu.Lock()
		server := m.server
		m.accounts[id] = ctx
		m.mu.Unlock()

		var broadcastFn func(string, interface{})
		if server != nil {
			broadcastFn = server.BroadcastEvent
		}
		sim := testmode.NewMessageSimulator(accDB, id, td, interval, broadcastFn)
		ctx.simulator = sim
		sim.Start()

		logger.Info("RestoreAccounts: restored account", "id", id)
	}
}

func (m *Manager) Login(name string) (accountID string, qrcodeURL string, err error) {
	if m.cfg.Testing.Enabled {
		return m.testLogin(name)
	}
	return "", "", fmt.Errorf("real WeChat login not implemented yet")
}

func (m *Manager) testLogin(name string) (string, string, error) {
	// 测试模式使用固定账号ID，保证重启后数据持久化到同一个数据库
	accountID := "acc_test"

	_, err := m.db.MainDB().Exec(
		`INSERT OR IGNORE INTO accounts (id, name, nickname, wxid, status, created_at) VALUES (?, ?, ?, ?, 'logging_in', ?)`,
		accountID, name, "测试用户", "wxid_mock_test", time.Now().Format(time.RFC3339),
	)
	if err != nil {
		return "", "", fmt.Errorf("create account record: %w", err)
	}
	// 每次登录更新状态，但不重置数据
	_, _ = m.db.MainDB().Exec(`UPDATE accounts SET status = 'logging_in' WHERE id = ?`, accountID)

	accDB, err := m.db.AccountDB(accountID)
	if err != nil {
		return "", "", fmt.Errorf("init account db: %w", err)
	}

	td, err := testmode.LoadTestData(m.cfg.Testing.DataFile)
	if err != nil {
		return "", "", fmt.Errorf("load test data: %w", err)
	}

	if err := m.insertTestData(accDB, td); err != nil {
		return "", "", fmt.Errorf("insert test data: %w", err)
	}

	ctx := &AccountContext{
		ID:       accountID,
		Name:     name,
		Nickname: "测试用户",
		WxID:     "wxid_mock_test",
		Status:   "logging_in",
		Bot:      testmode.NewMockBot(&m.cfg.Testing),
	}

	m.mu.Lock()
	m.accounts[accountID] = ctx
	server := m.server
	m.mu.Unlock()

	qrcodeURL := m.cfg.Testing.MockQrcode

	if server != nil {
		server.BroadcastEvent("event.login_qrcode", map[string]interface{}{
			"account_id": accountID,
			"qrcode_url": qrcodeURL,
		})
	}

	if m.cfg.Testing.AutoLogin {
		go func() {
			time.Sleep(2 * time.Second)

			m.mu.Lock()
			ctx.Status = "online"
			m.mu.Unlock()

			_, _ = m.db.MainDB().Exec(
				`UPDATE accounts SET status = 'online', last_login_at = ? WHERE id = ?`,
				time.Now().Format(time.RFC3339), accountID,
			)

			if server != nil {
				server.BroadcastEvent("event.account_status", map[string]interface{}{
					"account_id": accountID,
					"status":     "online",
					"nickname":   ctx.Nickname,
					"wxid":       ctx.WxID,
				})
			}

			logger.Info("Test account auto-logged in", "account", accountID)
		}()
	}

	interval := time.Duration(m.cfg.Testing.MessageInterval) * time.Second
	if interval <= 0 {
		interval = 30 * time.Second
	}

	var broadcastFn func(string, interface{})
	if server != nil {
		broadcastFn = server.BroadcastEvent
	}
	sim := testmode.NewMessageSimulator(accDB, accountID, td, interval, broadcastFn)
	ctx.simulator = sim
	sim.Start()

	logger.Info("Test login started", "account", accountID, "name", name)
	return accountID, qrcodeURL, nil
}

func (m *Manager) insertTestData(db *sql.DB, td *testmode.TestData) error {
	now := time.Now().Format(time.RFC3339)

	// 检查是否已有消息数据，有则跳过测试消息插入（避免重启后重复写入）
	var msgCount int
	_ = db.QueryRow(`SELECT COUNT(*) FROM messages`).Scan(&msgCount)
	skipMessages := msgCount > 0

	for _, u := range td.Users {
		remark := u.Remark
		if remark == "" {
			remark = u.Name
		}
		_, err := db.Exec(
			`INSERT OR REPLACE INTO contacts (id, username, nickname, remark_name, signature, sex, province, city, type, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'friend', ?)`,
			u.ID, u.Name, u.Nickname, remark, u.Signature, u.Sex, u.Province, u.City, now,
		)
		if err != nil {
			return fmt.Errorf("insert contact %s: %w", u.ID, err)
		}

		_, err = db.Exec(
			`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, updated_at) VALUES (?, ?, 'private', 0, ?)`,
			u.ID, u.Nickname, now,
		)
		if err != nil {
			return fmt.Errorf("insert conversation %s: %w", u.ID, err)
		}
		// 只更新显示名和时间，保留 is_pinned/is_muted 等用户设置
		_, _ = db.Exec(
			`UPDATE conversations SET display_name = ?, updated_at = ? WHERE id = ?`,
			u.Nickname, now, u.ID,
		)
	}

	for _, g := range td.Groups {
		_, err := db.Exec(
			`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, updated_at) VALUES (?, ?, 'group', 0, ?)`,
			g.ID, g.Name, now,
		)
		if err != nil {
			return fmt.Errorf("insert group conversation %s: %w", g.ID, err)
		}
		_, _ = db.Exec(
			`UPDATE conversations SET display_name = ?, updated_at = ? WHERE id = ?`,
			g.Name, now, g.ID,
		)
	}

	userMap := make(map[string]*testmode.TestUser)
	for i := range td.Users {
		userMap[td.Users[i].ID] = &td.Users[i]
	}

	if !skipMessages {
		for i, msg := range td.Messages {
			var conversationID string
			if msg.To == "mock_self" {
				conversationID = msg.From
			} else {
				conversationID = msg.To
			}

			senderName := msg.From
			if u, ok := userMap[msg.From]; ok {
				senderName = u.Nickname
			}

			msgTime := time.Now().Add(time.Duration(i) * time.Second).Format(time.RFC3339)
			_, err := db.Exec(
				`INSERT INTO messages (conversation_id, sender_id, sender_name, msg_type, content, is_from_self, created_at) VALUES (?, ?, ?, ?, ?, 0, ?)`,
				conversationID, msg.From, senderName, msg.Type, msg.Content, msgTime,
			)
			if err != nil {
				return fmt.Errorf("insert message: %w", err)
			}

			_, err = db.Exec(
				`UPDATE conversations SET last_message = ?, last_message_at = ?, unread_count = unread_count + 1, updated_at = ? WHERE id = ?`,
				msg.Content, msgTime, msgTime, conversationID,
			)
			if err != nil {
				return fmt.Errorf("update conversation: %w", err)
			}
		}
	}

	logger.Info("Test data inserted", "users", len(td.Users), "groups", len(td.Groups), "messages", len(td.Messages))
	return nil
}

func (m *Manager) Logout(accountID string) error {
	m.mu.Lock()
	ctx, ok := m.accounts[accountID]
	if !ok {
		m.mu.Unlock()
		return fmt.Errorf("account not found: %s", accountID)
	}

	if ctx.simulator != nil {
		ctx.simulator.Stop()
	}
	ctx.Status = "offline"
	delete(m.accounts, accountID)
	server := m.server
	m.mu.Unlock()

	_, _ = m.db.MainDB().Exec(
		`UPDATE accounts SET status = 'offline' WHERE id = ?`, accountID,
	)

	if server != nil {
		server.BroadcastEvent("event.account_status", map[string]interface{}{
			"account_id": accountID,
			"status":     "offline",
		})
	}

	logger.Info("Account logged out", "account", accountID)
	return nil
}

func (m *Manager) ListAccounts() []AccountInfo {
	rows, err := m.db.MainDB().Query(
		`SELECT id, name, nickname, status, COALESCE(wxid, '') FROM accounts ORDER BY created_at DESC`,
	)
	if err != nil {
		logger.Error("Failed to list accounts", "err", err)
		return nil
	}
	defer rows.Close()

	var accounts []AccountInfo
	for rows.Next() {
		var a AccountInfo
		if err := rows.Scan(&a.ID, &a.Name, &a.Nickname, &a.Status, &a.WxID); err != nil {
			logger.Error("Failed to scan account", "err", err)
			continue
		}
		accounts = append(accounts, a)
	}
	return accounts
}

func (m *Manager) GetAccount(accountID string) (*AccountContext, bool) {
	m.mu.RLock()
	defer m.mu.RUnlock()
	ctx, ok := m.accounts[accountID]
	return ctx, ok
}
