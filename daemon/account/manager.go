package account

import (
	"database/sql"
	"fmt"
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

func (m *Manager) Login(name string) (accountID string, qrcodeURL string, err error) {
	if m.cfg.Testing.Enabled {
		return m.testLogin(name)
	}
	return "", "", fmt.Errorf("real WeChat login not implemented yet")
}

func (m *Manager) testLogin(name string) (string, string, error) {
	accountID := fmt.Sprintf("acc_%d", time.Now().UnixMilli())

	_, err := m.db.MainDB().Exec(
		`INSERT INTO accounts (id, name, nickname, wxid, status, created_at) VALUES (?, ?, ?, ?, 'logging_in', ?)`,
		accountID, name, "测试用户", "wxid_mock_test", time.Now().Format(time.RFC3339),
	)
	if err != nil {
		return "", "", fmt.Errorf("create account record: %w", err)
	}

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

	for _, u := range td.Users {
		_, err := db.Exec(
			`INSERT OR REPLACE INTO contacts (id, username, nickname, type, updated_at) VALUES (?, ?, ?, 'friend', ?)`,
			u.ID, u.Name, u.Nickname, now,
		)
		if err != nil {
			return fmt.Errorf("insert contact %s: %w", u.ID, err)
		}

		_, err = db.Exec(
			`INSERT OR REPLACE INTO conversations (id, display_name, type, unread_count, updated_at) VALUES (?, ?, 'private', 0, ?)`,
			u.ID, u.Nickname, now,
		)
		if err != nil {
			return fmt.Errorf("insert conversation %s: %w", u.ID, err)
		}
	}

	for _, g := range td.Groups {
		_, err := db.Exec(
			`INSERT OR REPLACE INTO conversations (id, display_name, type, unread_count, updated_at) VALUES (?, ?, 'group', 0, ?)`,
			g.ID, g.Name, now,
		)
		if err != nil {
			return fmt.Errorf("insert group conversation %s: %w", g.ID, err)
		}
	}

	userMap := make(map[string]*testmode.TestUser)
	for i := range td.Users {
		userMap[td.Users[i].ID] = &td.Users[i]
	}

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
