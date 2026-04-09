package account

import (
	"database/sql"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"github.com/eatmoreapple/openwechat"
	"github.com/qiuchao/wechat-cli/daemon/config"
	"github.com/qiuchao/wechat-cli/daemon/logger"
	"github.com/qiuchao/wechat-cli/daemon/storage"
	testmode "github.com/qiuchao/wechat-cli/daemon/testing"
	"github.com/qiuchao/wechat-cli/daemon/wechat"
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
	RealBot   *wechat.RealBot
	simulator *testmode.MessageSimulator
	downloader *wechat.MediaDownloader
	lastMsgPerConv map[string]*openwechat.Message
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

func (m *Manager) IsTestMode() bool {
	return m.cfg.Testing.Enabled
}

func (m *Manager) Shutdown() {
	logger.Info("[Shutdown] starting graceful shutdown of all accounts")
	m.mu.Lock()
	defer m.mu.Unlock()
	count := len(m.accounts)
	logger.Info("[Shutdown] active accounts to clean up", "count", count)
	for id, ctx := range m.accounts {
		logger.Info("[Shutdown] cleaning up account", "id", id, "status", ctx.Status)
		if ctx.simulator != nil {
			ctx.simulator.Stop()
			logger.Info("[Shutdown] simulator stopped", "id", id)
		}
		if ctx.downloader != nil {
			ctx.downloader.Stop()
			logger.Info("[Shutdown] downloader stopped", "id", id)
		}
		if ctx.RealBot != nil {
			logger.Info("[Shutdown] dumping hot reload storage", "id", id)
			ctx.RealBot.DumpHotReloadStorage()
		}
		logger.Info("[Shutdown] account cleaned up", "id", id)
	}
	logger.Info("[Shutdown] all accounts cleaned up")
}

// migrateToFixedAccountID migrates old timestamp-format accounts (acc_<timestamp>) to fixed acc_test.
func (m *Manager) migrateToFixedAccountID() {
	const fixedID = "acc_test"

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

	var existingCount int
	_ = m.db.MainDB().QueryRow(`SELECT COUNT(*) FROM accounts WHERE id = ?`, fixedID).Scan(&existingCount)

	dataDir := m.db.DataDir()
	accountsDir := filepath.Join(dataDir, "accounts")

	for _, old := range oldAccounts {
		oldDBPath := filepath.Join(accountsDir, old.id+".db")

		if existingCount == 0 {
			newDBPath := filepath.Join(accountsDir, fixedID+".db")
			if _, err := os.Stat(oldDBPath); err == nil {
				if err := os.Rename(oldDBPath, newDBPath); err == nil {
					_ = os.Rename(oldDBPath+"-wal", newDBPath+"-wal")
					_ = os.Rename(oldDBPath+"-shm", newDBPath+"-shm")
					logger.Info("Migrated account db", "from", old.id, "to", fixedID)
				}
			}
			_, _ = m.db.MainDB().Exec(
				`INSERT OR IGNORE INTO accounts (id, name, nickname, wxid, status, created_at) VALUES (?, ?, ?, ?, 'online', ?)`,
				fixedID, old.name, old.nickname, old.wxid, time.Now().Format(time.RFC3339),
			)
			existingCount = 1
		} else {
			_ = os.Remove(oldDBPath)
			_ = os.Remove(oldDBPath + "-wal")
			_ = os.Remove(oldDBPath + "-shm")
		}

		_, _ = m.db.MainDB().Exec(`DELETE FROM accounts WHERE id = ?`, old.id)
		logger.Info("Removed old account record", "id", old.id)
	}
}

// RestoreAccounts restores accounts from main.db on startup.
// In test mode: creates mock bot + message simulator.
// In real mode: marks previously online accounts for re-login.
func (m *Manager) RestoreAccounts() {
	if m.cfg.Testing.Enabled {
		m.restoreTestAccounts()
		return
	}
	m.restoreRealAccounts()
}

func (m *Manager) restoreTestAccounts() {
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

		var cnt int
		_ = accDB.QueryRow(`SELECT COUNT(*) FROM contacts`).Scan(&cnt)
		if cnt == 0 {
			logger.Info("RestoreAccounts: inserting test data", "account", id)
			if err := m.insertTestData(accDB, td); err != nil {
				logger.Error("RestoreAccounts: insert test data", "err", err)
				continue
			}
		}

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

		logger.Info("RestoreAccounts: restored test account", "id", id)
	}
}

func (m *Manager) restoreRealAccounts() {
	logger.Info("[RestoreReal] checking for accounts to restore")
	rows, err := m.db.MainDB().Query(
		`SELECT id, name, nickname, wxid FROM accounts WHERE status = 'online'`,
	)
	if err != nil {
		logger.Error("[RestoreReal] query failed", "err", err)
		return
	}
	defer rows.Close()

	count := 0
	for rows.Next() {
		var id, name, nickname, wxid string
		if err := rows.Scan(&id, &name, &nickname, &wxid); err != nil {
			logger.Error("[RestoreReal] scan failed", "err", err)
			continue
		}
		count++
		_, _ = m.db.MainDB().Exec(
			`UPDATE accounts SET status = 'reconnecting' WHERE id = ?`, id,
		)
		logger.Info("[RestoreReal] account marked for reconnection, launching auto-relogin", "id", id, "name", name, "nickname", nickname)

		go m.attemptAutoRelogin(id, name, nickname, wxid)
	}
	logger.Info("[RestoreReal] done", "accountsToRestore", count)
}

func (m *Manager) attemptAutoRelogin(accountID, name, nickname, wxid string) {
	defer func() {
		if r := recover(); r != nil {
			logger.Error("[AutoRelogin] panic recovered", "accountID", accountID, "panic", r)
			_, _ = m.db.MainDB().Exec(`UPDATE accounts SET status = 'offline' WHERE id = ?`, accountID)
		}
	}()
	maxRetries := 3
	delays := []time.Duration{5 * time.Second, 15 * time.Second, 30 * time.Second}

	logger.Info("[AutoRelogin] starting", "accountID", accountID, "name", name, "nickname", nickname, "maxRetries", maxRetries)

	if !m.cfg.Login.PushLoginEnabled && !m.cfg.Login.HotLoginEnabled {
		logger.Info("[AutoRelogin] both push and hot login disabled, marking offline", "accountID", accountID)
		_, _ = m.db.MainDB().Exec(`UPDATE accounts SET status = 'offline' WHERE id = ?`, accountID)
		return
	}

	m.mu.RLock()
	server := m.server
	m.mu.RUnlock()

	for attempt := 0; attempt < maxRetries; attempt++ {
		if attempt > 0 {
			delay := delays[attempt-1]
			logger.Info("[AutoRelogin] waiting before retry", "accountID", accountID, "attempt", attempt+1, "delay", delay)
			time.Sleep(delay)
		}

		logger.Info("[AutoRelogin] attempt", "accountID", accountID, "attempt", attempt+1)

		realBot := wechat.NewRealBot(m.cfg)
		if m.cfg.Login.HotLoginEnabled {
			realBot.SetStorage(wechat.NewDBHotReloadStorage(m.db.MainDB(), accountID))
		}

		accDB, err := m.db.AccountDB(accountID)
		if err != nil {
			logger.Error("[AutoRelogin] failed to open account DB", "accountID", accountID, "err", err)
			continue
		}

		ctx := &AccountContext{
			ID:       accountID,
			Name:     name,
			Nickname: nickname,
			WxID:     wxid,
			Status:   "reconnecting",
			Bot:      realBot,
			RealBot:  realBot,
		}

		if m.cfg.Media.AutoDownload {
			mediaDir := config.ExpandPath(m.cfg.Media.DownloadDir)
			ctx.downloader = wechat.NewMediaDownloader(mediaDir, m.cfg.Media.Concurrency)
		}

		m.mu.Lock()
		m.accounts[accountID] = ctx
		m.mu.Unlock()

		m.setupRealBotCallbacks(realBot, accountID, name, accDB, server)

		if err := realBot.LoginAutoOnly(); err != nil {
			logger.Warn("[AutoRelogin] attempt failed", "accountID", accountID, "attempt", attempt+1, "err", err)
			m.mu.Lock()
			if ctx.downloader != nil {
				ctx.downloader.Stop()
			}
			delete(m.accounts, accountID)
			m.mu.Unlock()
			continue
		}

		logger.Info("[AutoRelogin] succeeded", "accountID", accountID, "attempt", attempt+1)
		return
	}

	logger.Warn("[AutoRelogin] all retries exhausted, marking offline", "accountID", accountID)
	_, _ = m.db.MainDB().Exec(`UPDATE accounts SET status = 'offline' WHERE id = ?`, accountID)
	if server != nil {
		server.BroadcastEvent("event.account_status", map[string]interface{}{
			"account_id": accountID,
			"status":     "offline",
		})
	}
}

func (m *Manager) Login(name string) (accountID string, qrcodeURL string, err error) {
	if m.cfg.Testing.Enabled {
		return m.testLogin(name)
	}
	return m.realLogin(name)
}

func (m *Manager) realLogin(name string) (string, string, error) {
	logger.Info("[realLogin] starting", "name", name)

	var accountID string
	err := m.db.MainDB().QueryRow(
		`SELECT id FROM accounts WHERE name = ? ORDER BY created_at DESC LIMIT 1`, name,
	).Scan(&accountID)
	if err != nil || accountID == "" {
		accountID = fmt.Sprintf("acc_%s", name)
		logger.Info("[realLogin] no existing account found, using new ID", "accountID", accountID)
	} else {
		logger.Info("[realLogin] reusing existing account", "accountID", accountID)
	}

	// If there's already a login in progress for this account, clean up the old one
	m.mu.Lock()
	if existing, ok := m.accounts[accountID]; ok {
		logger.Info("[realLogin] existing context found, cleaning up", "accountID", accountID, "oldStatus", existing.Status)
		if existing.RealBot != nil {
			existing.RealBot.Logout()
		}
		if existing.downloader != nil {
			existing.downloader.Stop()
		}
		delete(m.accounts, accountID)
	}
	m.mu.Unlock()

	_, err = m.db.MainDB().Exec(
		`INSERT OR IGNORE INTO accounts (id, name, nickname, wxid, status, created_at) VALUES (?, ?, '', '', 'logging_in', ?)`,
		accountID, name, time.Now().Format(time.RFC3339),
	)
	_, _ = m.db.MainDB().Exec(`UPDATE accounts SET status = 'logging_in' WHERE id = ?`, accountID)
	if err != nil {
		logger.Error("[realLogin] failed to create account record", "err", err)
		return "", "", fmt.Errorf("create account record: %w", err)
	}

	accDB, err := m.db.AccountDB(accountID)
	if err != nil {
		logger.Error("[realLogin] failed to init account DB", "accountID", accountID, "err", err)
		return "", "", fmt.Errorf("init account db: %w", err)
	}
	logger.Info("[realLogin] account DB ready", "accountID", accountID)

	realBot := wechat.NewRealBot(m.cfg)
	if m.cfg.Login.HotLoginEnabled {
		logger.Info("[realLogin] setting DB hot reload storage", "accountID", accountID)
		realBot.SetStorage(wechat.NewDBHotReloadStorage(m.db.MainDB(), accountID))
	} else {
		logger.Info("[realLogin] hot login disabled, no storage set")
	}

	m.mu.RLock()
	server := m.server
	m.mu.RUnlock()

	realBot.OnQrCode = func(qrcodeURL string) {
		logger.Info("[realLogin] OnQrCode callback fired, broadcasting to TUI", "accountID", accountID, "url", qrcodeURL)
		if server != nil {
			server.BroadcastEvent("event.login_qrcode", map[string]interface{}{
				"account_id": accountID,
				"qrcode_url": qrcodeURL,
			})
		} else {
			logger.Warn("[realLogin] OnQrCode: no server to broadcast to")
		}
	}

	m.setupRealBotCallbacks(realBot, accountID, name, accDB, server)

	ctx := &AccountContext{
		ID:      accountID,
		Name:    name,
		Status:  "logging_in",
		Bot:     realBot,
		RealBot: realBot,
	}

	if m.cfg.Media.AutoDownload {
		mediaDir := config.ExpandPath(m.cfg.Media.DownloadDir)
		ctx.downloader = wechat.NewMediaDownloader(mediaDir, m.cfg.Media.Concurrency)
		logger.Info("[realLogin] media downloader initialized", "dir", mediaDir)
	}

	m.mu.Lock()
	m.accounts[accountID] = ctx
	m.mu.Unlock()

	logger.Info("[realLogin] launching login goroutine", "accountID", accountID)
	go func() {
		defer func() {
			if r := recover(); r != nil {
				logger.Error("[realLogin] goroutine panic recovered", "accountID", accountID, "panic", r)
				m.mu.Lock()
				ctx.Status = "login_failed"
				m.mu.Unlock()
				_, _ = m.db.MainDB().Exec(`UPDATE accounts SET status = 'login_failed' WHERE id = ?`, accountID)
			}
		}()
		logger.Info("[realLogin] goroutine: calling realBot.Login()")
		if err := realBot.Login(); err != nil {
			logger.Error("[realLogin] goroutine: login failed", "accountID", accountID, "err", err)
			m.mu.Lock()
			ctx.Status = "login_failed"
			m.mu.Unlock()
			_, _ = m.db.MainDB().Exec(`UPDATE accounts SET status = 'login_failed' WHERE id = ?`, accountID)
			if server != nil {
				server.BroadcastEvent("event.account_status", map[string]interface{}{
					"account_id": accountID,
					"status":     "login_failed",
					"error":      err.Error(),
				})
			}
		} else {
			logger.Info("[realLogin] goroutine: login completed successfully", "accountID", accountID)
		}
	}()

	logger.Info("[realLogin] returning immediately (login runs async)", "accountID", accountID)
	return accountID, "", nil
}

func (m *Manager) setupRealBotCallbacks(realBot *wechat.RealBot, accountID, name string, accDB *sql.DB, server BroadcastServer) {
	logger.Info("[Callbacks] setting up callbacks", "accountID", accountID, "name", name)

	realBot.OnScanned = func() {
		logger.Info("[Callbacks] OnScanned fired, broadcasting event.login_scanned", "accountID", accountID)
		if server != nil {
			server.BroadcastEvent("event.login_scanned", map[string]interface{}{
				"account_id": accountID,
			})
		}
	}

	realBot.OnConfirmed = func() {
		logger.Info("[Callbacks] OnConfirmed fired, broadcasting event.login_confirmed", "accountID", accountID)
		if server != nil {
			server.BroadcastEvent("event.login_confirmed", map[string]interface{}{
				"account_id": accountID,
			})
		}
	}

	realBot.OnLogin = func(user UserInfo) {
		defer func() {
			if r := recover(); r != nil {
				logger.Error("[Callbacks] OnLogin panic recovered", "accountID", accountID, "panic", r)
			}
		}()
		logger.Info("[Callbacks] OnLogin fired", "accountID", accountID, "nickname", user.Nickname, "wxid", user.WxID)
		m.mu.Lock()
		ctx, ok := m.accounts[accountID]
		if ok {
			ctx.Nickname = user.Nickname
			ctx.WxID = user.WxID
			ctx.Status = "online"
			ctx.RealBot = realBot
			ctx.Bot = realBot
			logger.Info("[Callbacks] account context updated to online", "accountID", accountID)
		} else {
			logger.Warn("[Callbacks] OnLogin: account context not found in map", "accountID", accountID)
		}
		m.mu.Unlock()

		logger.Info("[Callbacks] saving hot reload data after login", "accountID", accountID)
		realBot.DumpHotReloadStorage()

		var prevWxID string
		_ = m.db.MainDB().QueryRow(`SELECT COALESCE(wxid, '') FROM accounts WHERE id = ?`, accountID).Scan(&prevWxID)
		if prevWxID != "" && prevWxID != user.WxID {
			logger.Warn("[Callbacks] wxid changed (different login?), keeping existing data",
				"accountID", accountID, "oldWxID", prevWxID, "newWxID", user.WxID)
		}

		_, _ = m.db.MainDB().Exec(
			`UPDATE accounts SET status = 'online', nickname = ?, wxid = ?, last_login_at = ? WHERE id = ?`,
			user.Nickname, user.WxID, time.Now().Format(time.RFC3339), accountID,
		)

		logger.Info("[Callbacks] syncing contacts and groups...", "accountID", accountID)
		m.syncContactsAndGroups(realBot, accountID, accDB)

		if server != nil {
			logger.Info("[Callbacks] broadcasting event.account_status=online", "accountID", accountID)
			server.BroadcastEvent("event.account_status", map[string]interface{}{
				"account_id": accountID,
				"status":     "online",
				"nickname":   user.Nickname,
				"wxid":       user.WxID,
			})
		}
		logger.Info("[Callbacks] login flow completed", "account", accountID, "nickname", user.Nickname)
	}

	realBot.OnLogout = func() {
		defer func() {
			if r := recover(); r != nil {
				logger.Error("[Callbacks] OnLogout panic recovered", "accountID", accountID, "panic", r)
			}
		}()
		logger.Info("[Callbacks] OnLogout fired, attempting auto-reconnect", "accountID", accountID)

		realBot.DumpHotReloadStorage()

		m.mu.Lock()
		var savedNickname, savedWxID string
		if ctx, ok := m.accounts[accountID]; ok {
			savedNickname = ctx.Nickname
			savedWxID = ctx.WxID
			ctx.Status = "reconnecting"
			if ctx.downloader != nil {
				ctx.downloader.Stop()
				logger.Info("[Callbacks] media downloader stopped", "accountID", accountID)
			}
		}
		delete(m.accounts, accountID)
		m.mu.Unlock()

		_, _ = m.db.MainDB().Exec(`UPDATE accounts SET status = 'reconnecting' WHERE id = ?`, accountID)

		if server != nil {
			server.BroadcastEvent("event.account_status", map[string]interface{}{
				"account_id": accountID,
				"status":     "reconnecting",
			})
		}

		logger.Info("[Callbacks] starting auto-reconnect after logout", "accountID", accountID)
		go m.attemptAutoRelogin(accountID, name, savedNickname, savedWxID)
	}

	realBot.OnMessage = func(msg *wechat.WeChatMessage) {
		m.handleRealMessage(accountID, accDB, msg, server)
	}

	realBot.OnFriendAdd = func(msg *openwechat.Message) {
		logger.Info("[Callbacks] friend add request received", "account", accountID)
		now := time.Now().Format(time.RFC3339)
		senderInfo, err := msg.Sender()
		fromID := ""
		fromName := "未知用户"
		if err == nil && senderInfo != nil {
			fromID = senderInfo.UserName
			fromName = senderInfo.NickName
		}
		realBot.StoreFriendRequest(fromID, msg)
		result, dbErr := accDB.Exec(
			`INSERT INTO friend_requests (from_id, from_name, hello_msg, status, created_at) VALUES (?, ?, ?, 'pending', ?)`,
			fromID, fromName, msg.Content, now,
		)
		if dbErr != nil {
			logger.Error("Failed to insert friend request", "err", dbErr)
			return
		}
		reqID, _ := result.LastInsertId()
		if server != nil {
			server.BroadcastEvent("event.friend_request", map[string]interface{}{
				"account_id": accountID,
				"request": map[string]interface{}{
					"id":        reqID,
					"from_id":   fromID,
					"from_name": fromName,
					"hello_msg": msg.Content,
					"status":    "pending",
				},
			})
		}
	}
}

func (m *Manager) syncContactsAndGroups(realBot *wechat.RealBot, accountID string, accDB *sql.DB) {
	now := time.Now().Format(time.RFC3339)

	friends, err := realBot.Friends()
	if err != nil {
		logger.Error("Failed to sync friends", "account", accountID, "err", err)
	} else {
		for _, f := range friends {
			remarkName := f.RemarkName
			if remarkName == "" {
				remarkName = f.NickName
			}
			// 检查是否有旧 UserName 对应同一联系人（nickname+remarkName 相同但 id 不同）
			// 若有，将旧会话的消息迁移到新 id，删除旧记录，避免重复会话
			var oldID string
			_ = accDB.QueryRow(
				`SELECT id FROM contacts WHERE id != ? AND nickname = ? AND remark_name = ? AND type = 'friend' LIMIT 1`,
				f.UserName, f.NickName, remarkName,
			).Scan(&oldID)
			if oldID != "" {
				_, _ = accDB.Exec(`DROP TRIGGER IF EXISTS messages_au`)
				_, _ = accDB.Exec(`DROP TRIGGER IF EXISTS messages_ai`)
				_, _ = accDB.Exec(`UPDATE messages SET conversation_id = ? WHERE conversation_id = ?`, f.UserName, oldID)
				// 迁移置顶等状态
				var isPinned, unreadCount int
				var lastMsg, lastMsgAt, draft string
				_ = accDB.QueryRow(`SELECT is_pinned, unread_count, COALESCE(last_message,''), COALESCE(last_message_at,''), COALESCE(draft,'') FROM conversations WHERE id = ?`, oldID).
					Scan(&isPinned, &unreadCount, &lastMsg, &lastMsgAt, &draft)
				_, _ = accDB.Exec(`DELETE FROM conversations WHERE id = ?`, oldID)
				_, _ = accDB.Exec(`DELETE FROM contacts WHERE id = ?`, oldID)
				// 用旧会话的状态创建新会话
				_, _ = accDB.Exec(
					`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, is_pinned, last_message, last_message_at, draft, updated_at) VALUES (?, ?, 'private', ?, ?, ?, ?, ?, ?)`,
					f.UserName, remarkName, unreadCount, isPinned, lastMsg, lastMsgAt, draft, now,
				)
				logger.Info("Migrated conversation to new UserName", "old", oldID, "new", f.UserName, "name", remarkName)
			}
			_, _ = accDB.Exec(
				`INSERT OR REPLACE INTO contacts (id, username, nickname, remark_name, avatar_url, signature, sex, province, city, type, updated_at)
				 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'friend', ?)`,
				f.UserName, f.UserName, f.NickName, remarkName, f.HeadImgUrl, f.Signature, f.Sex, f.Province, f.City, now,
			)
			_, _ = accDB.Exec(
				`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, updated_at) VALUES (?, ?, 'private', 0, ?)`,
				f.UserName, remarkName, now,
			)
			// 同步手机端置顶状态（ContactFlag == 2051 表示置顶）
			if f.IsPin() {
				_, _ = accDB.Exec(`UPDATE conversations SET is_pinned = 1 WHERE id = ?`, f.UserName)
			}
		}
		logger.Info("Friends synced", "account", accountID, "count", len(friends))
	}

	groups, err := realBot.Groups()
	if err != nil {
		logger.Error("Failed to sync groups", "account", accountID, "err", err)
	} else {
		for _, g := range groups {
			// 检查是否有同名旧记录（UserName 变了），若有则迁移消息和状态后删除旧记录
			var oldID string
			_ = accDB.QueryRow(
				`SELECT id FROM conversations WHERE id != ? AND display_name = ? AND type = 'group' LIMIT 1`,
				g.UserName, g.NickName,
			).Scan(&oldID)
			if oldID != "" {
				_, _ = accDB.Exec(`UPDATE messages SET conversation_id = ? WHERE conversation_id = ?`, g.UserName, oldID)
				var isPinned, unreadCount int
				var lastMsg, lastMsgAt, draft string
				_ = accDB.QueryRow(
					`SELECT is_pinned, unread_count, COALESCE(last_message,''), COALESCE(last_message_at,''), COALESCE(draft,'') FROM conversations WHERE id = ?`, oldID,
				).Scan(&isPinned, &unreadCount, &lastMsg, &lastMsgAt, &draft)
				_, _ = accDB.Exec(`DELETE FROM conversations WHERE id = ?`, oldID)
				_, _ = accDB.Exec(
					`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, is_pinned, last_message, last_message_at, draft, updated_at) VALUES (?, ?, 'group', ?, ?, ?, ?, ?, ?)`,
					g.UserName, g.NickName, unreadCount, isPinned, lastMsg, lastMsgAt, draft, now,
				)
				logger.Info("Migrated group to new UserName", "old", oldID, "new", g.UserName, "name", g.NickName)
			}
			_, _ = accDB.Exec(
				`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, updated_at) VALUES (?, ?, 'group', 0, ?)`,
				g.UserName, g.NickName, now,
			)
			_, _ = accDB.Exec(
				`UPDATE conversations SET display_name = ?, updated_at = ? WHERE id = ?`,
				g.NickName, now, g.UserName,
			)
			if g.IsPin() {
				_, _ = accDB.Exec(`UPDATE conversations SET is_pinned = 1 WHERE id = ?`, g.UserName)
			}
		}
		logger.Info("Groups synced", "account", accountID, "count", len(groups))
	}

	// Sync official accounts (公众号)
	self := realBot.GetSelf()
	if self == nil {
		return
	}
	mps, err := self.Mps()
	if err != nil {
		logger.Warn("Failed to sync official accounts", "account", accountID, "err", err)
	} else {
		for _, mp := range mps {
			// 查找同名旧记录（nickname 相同但 id 不同），迁移后删除，避免重复
			rows, _ := accDB.Query(
				`SELECT id FROM contacts WHERE id != ? AND nickname = ? AND type = 'official'`,
				mp.UserName, mp.NickName,
			)
			var oldIDs []string
			for rows.Next() {
				var oldID string
				if rows.Scan(&oldID) == nil {
					oldIDs = append(oldIDs, oldID)
				}
			}
			rows.Close()
			for _, oldID := range oldIDs {
				// 迁移消息
				_, _ = accDB.Exec(`UPDATE messages SET conversation_id = ? WHERE conversation_id = ?`, mp.UserName, oldID)
				// 迁移会话状态（置顶、未读等）
				var isPinned, unreadCount int
				var lastMsg, lastMsgAt, draft string
				_ = accDB.QueryRow(
					`SELECT is_pinned, unread_count, COALESCE(last_message,''), COALESCE(last_message_at,''), COALESCE(draft,'') FROM conversations WHERE id = ?`, oldID,
				).Scan(&isPinned, &unreadCount, &lastMsg, &lastMsgAt, &draft)
				_, _ = accDB.Exec(`DELETE FROM conversations WHERE id = ?`, oldID)
				_, _ = accDB.Exec(`DELETE FROM contacts WHERE id = ?`, oldID)
				// 用旧会话状态初始化新会话（若尚未存在）
				_, _ = accDB.Exec(
					`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, is_pinned, last_message, last_message_at, draft, updated_at) VALUES (?, ?, 'official', ?, ?, ?, ?, ?, ?)`,
					mp.UserName, mp.NickName, unreadCount, isPinned, lastMsg, lastMsgAt, draft, now,
				)
				logger.Info("Migrated official account to new UserName", "old", oldID, "new", mp.UserName, "name", mp.NickName)
			}
			_, _ = accDB.Exec(
				`INSERT OR REPLACE INTO contacts (id, username, nickname, remark_name, avatar_url, type, updated_at)
				 VALUES (?, ?, ?, ?, ?, 'official', ?)`,
				mp.UserName, mp.UserName, mp.NickName, mp.NickName, mp.HeadImgUrl, now,
			)
			_, _ = accDB.Exec(
				`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, updated_at) VALUES (?, ?, 'official', 0, ?)`,
				mp.UserName, mp.NickName, now,
			)
			_, _ = accDB.Exec(`UPDATE conversations SET type = 'official' WHERE id = ?`, mp.UserName)
		}
		logger.Info("Official accounts synced", "account", accountID, "count", len(mps))
	}
}

func (m *Manager) handleRealMessage(accountID string, accDB *sql.DB, msg *wechat.WeChatMessage, server BroadcastServer) {
	defer func() {
		if r := recover(); r != nil {
			logger.Error("[handleRealMessage] panic recovered", "accountID", accountID, "panic", r)
		}
	}()
	now := time.Now().Format(time.RFC3339)

	var conversationID string
	if msg.IsGroup {
		conversationID = msg.GroupID
	} else if msg.IsSelf {
		conversationID = msg.ToUserName
	} else {
		conversationID = msg.FromUserName
	}

	msgType := string(msg.MsgType)
	content := msg.Content

	var extraDataStr string
	if len(msg.ExtraData) > 0 {
		if edBytes, err := json.Marshal(msg.ExtraData); err == nil {
			extraDataStr = string(edBytes)
		}
	}

	// Ensure conversation record exists for new contacts
	var convType string
	if msg.IsGroup {
		convType = "group"
	} else {
		convType = "private"
	}
	displayName := msg.SenderNickname
	if msg.IsGroup {
		displayName = msg.GroupName
	}
	// 公众号消息直接标记为 official
	if msg.IsOfficial {
		convType = "official"
	} else {
		// 从 contacts 表读取正确的类型（兜底）
		var contactType string
		_ = accDB.QueryRow(`SELECT COALESCE(type,'') FROM contacts WHERE id = ?`, conversationID).Scan(&contactType)
		if contactType == "official" {
			convType = "official"
		}
	}
	_, _ = accDB.Exec(
		`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, updated_at) VALUES (?, ?, ?, 0, ?)`,
		conversationID, displayName, convType, now,
	)
	// 如果会话已存在但 type 是 private 而实际是 official，纠正过来
	if convType == "official" {
		_, _ = accDB.Exec(`UPDATE conversations SET type='official' WHERE id=? AND type!='official'`, conversationID)
	}

	// 自己发的消息：handleSendText 已经插入过一条（有正确 content），
	// 微信服务器回显时不重复插入：
	//   - content 不为空时，匹配已有记录复用 msgID
	//   - content 为空时（媒体消息回显等），直接跳过不插入
	var msgID int64
	if msg.IsSelf {
		if content == "" {
			// 空内容回显，跳过插入，只更新会话 last_message
			goto afterInsert
		}
		var existingID int64
		_ = accDB.QueryRow(
			`SELECT id FROM messages WHERE conversation_id = ? AND is_from_self = 1 AND content = ? AND created_at >= datetime(?, '-30 seconds') ORDER BY id DESC LIMIT 1`,
			conversationID, content, now,
		).Scan(&existingID)
		if existingID > 0 {
			msgID = existingID
			goto afterInsert
		}
	}
	{
		result, err := accDB.Exec(
			`INSERT INTO messages (conversation_id, sender_id, sender_name, msg_type, content, extra_data, is_from_self, created_at)
			 VALUES (?, ?, ?, ?, ?, ?, ?, ?)`,
			conversationID, msg.SenderID, msg.SenderNickname, msgType, content, extraDataStr,
			boolToInt(msg.IsSelf), now,
		)
		if err != nil {
			logger.Error("Failed to insert real message", "err", err)
			return
		}
		msgID, _ = result.LastInsertId()
	}
afterInsert:

	displayContent := content
	switch msg.MsgType {
	case wechat.MsgTypeImage:
		displayContent = "[图片]"
	case wechat.MsgTypeVoice:
		displayContent = "[语音]"
	case wechat.MsgTypeVideo:
		displayContent = "[视频]"
	case wechat.MsgTypeFile:
		displayContent = "[文件]"
	case wechat.MsgTypeLocation:
		displayContent = "[位置]"
	case wechat.MsgTypeCard:
		displayContent = "[名片]"
	case wechat.MsgTypeRedPacket:
		displayContent = "[红包]"
	case wechat.MsgTypeTransfer:
		displayContent = "[转账]"
	case wechat.MsgTypeEmoticon:
		displayContent = "[表情]"
	case wechat.MsgTypeTickle:
		displayContent = content
	case wechat.MsgTypeRecalled:
		displayContent = "[撤回了一条消息]"
	case wechat.MsgTypeArticle:
		displayContent = "[文章]"
		if msg.ExtraData != nil {
			if t := msg.ExtraData["article_title"]; t != "" {
				displayContent = "[文章] " + t
			}
		}
	case wechat.MsgTypeVoipInvite:
		displayContent = "[语音/视频通话]"
	case wechat.MsgTypeGroupRename:
		displayContent = content
	case wechat.MsgTypeFriendAdd:
		displayContent = "[好友请求]"
		if msg.ExtraData != nil {
			if c := msg.ExtraData["verify_content"]; c != "" {
				displayContent = "[好友请求] " + c
			}
		}
	}

	if !msg.IsSelf {
		_, _ = accDB.Exec(
			`UPDATE conversations SET last_message = ?, last_message_at = ?, unread_count = unread_count + 1, updated_at = ? WHERE id = ?`,
			displayContent, now, now, conversationID,
		)
	} else {
		_, _ = accDB.Exec(
			`UPDATE conversations SET last_message = ?, last_message_at = ?, updated_at = ? WHERE id = ?`,
			displayContent, now, now, conversationID,
		)
	}

	// Store last raw message per conversation for AsRead
	if msg.RawMsg != nil {
		m.mu.Lock()
		accCtx, accOk := m.accounts[accountID]
		if accOk {
			if accCtx.lastMsgPerConv == nil {
				accCtx.lastMsgPerConv = make(map[string]*openwechat.Message)
			}
			accCtx.lastMsgPerConv[conversationID] = msg.RawMsg
		}
		m.mu.Unlock()
	}

	// Handle recalled messages: mark original as revoked
	if msg.MsgType == wechat.MsgTypeRecalled && msg.RawMsg != nil {
		if revokeMsg, err := msg.RawMsg.RevokeMsg(); err == nil && revokeMsg != nil {
			revokedMsgID := revokeMsg.RevokeMsg.MsgId
			if revokedMsgID > 0 {
				_, _ = accDB.Exec(
					`UPDATE messages SET is_revoked = 1, original_content = content WHERE conversation_id = ? AND is_revoked = 0 ORDER BY id DESC LIMIT 1`,
					conversationID,
				)
			}
			logger.Info("Message recalled", "conversation", conversationID, "revoked_msg_id", revokedMsgID, "replace_msg", revokeMsg.RevokeMsg.ReplaceMsg)
		}
	}

	// Auto-download media
	if msg.RawMsg != nil && (msg.MsgType == wechat.MsgTypeImage || msg.MsgType == wechat.MsgTypeVoice ||
		msg.MsgType == wechat.MsgTypeVideo || msg.MsgType == wechat.MsgTypeFile) {
		m.mu.RLock()
		ctx, ok := m.accounts[accountID]
		m.mu.RUnlock()
		if ok && ctx.downloader != nil {
			ctx.downloader.DownloadAsync(msg.RawMsg, msgType, accountID, func(localPath string, fileSize int64, dlErr error) {
				if dlErr != nil {
					logger.Error("Media download failed", "msg_id", msgID, "err", dlErr)
					return
				}
				_, _ = accDB.Exec(
					`UPDATE messages SET media_local_path = ? WHERE id = ?`, localPath, msgID,
				)
				_, _ = accDB.Exec(
					`INSERT INTO media (message_id, type, local_path, file_size, download_status) VALUES (?, ?, ?, ?, 'done')`,
					msgID, msgType, localPath, fileSize,
				)
				logger.Debug("Media saved", "msg_id", msgID, "path", localPath)
			})
		}
	}

	if server != nil {
		server.BroadcastEvent("event.new_message", map[string]interface{}{
			"account_id": accountID,
			"message": map[string]interface{}{
				"id":              msgID,
				"conversation_id": conversationID,
				"sender_id":       msg.SenderID,
				"sender_name":     msg.SenderNickname,
				"msg_type":        msgType,
				"content":         content,
				"extra_data":      extraDataStr,
				"is_from_self":    msg.IsSelf,
				"is_at":           msg.IsAt,
				"created_at":      now,
			},
		})

		var displayName string
		row := accDB.QueryRow(`SELECT display_name FROM conversations WHERE id = ?`, conversationID)
		_ = row.Scan(&displayName)
		var unreadCount int
		row = accDB.QueryRow(`SELECT unread_count FROM conversations WHERE id = ?`, conversationID)
		_ = row.Scan(&unreadCount)

		server.BroadcastEvent("event.conversation_updated", map[string]interface{}{
			"account_id": accountID,
			"conversation": map[string]interface{}{
				"id":               conversationID,
				"display_name":     displayName,
				"last_message":     displayContent,
				"last_message_at":  now,
				"unread_count":     unreadCount,
				"last_sender_name": msg.SenderNickname,
				"last_is_from_self": msg.IsSelf,
			},
		})
	}
}

func boolToInt(b bool) int {
	if b {
		return 1
	}
	return 0
}

func (m *Manager) testLogin(name string) (string, string, error) {
	accountID := "acc_test"

	_, err := m.db.MainDB().Exec(
		`INSERT OR IGNORE INTO accounts (id, name, nickname, wxid, status, created_at) VALUES (?, ?, ?, ?, 'logging_in', ?)`,
		accountID, name, "测试用户", "wxid_mock_test", time.Now().Format(time.RFC3339),
	)
	if err != nil {
		return "", "", fmt.Errorf("create account record: %w", err)
	}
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
	logger.Info("[Logout] requested", "accountID", accountID)
	m.mu.Lock()
	ctx, ok := m.accounts[accountID]
	if !ok {
		m.mu.Unlock()
		logger.Warn("[Logout] account not found in active accounts", "accountID", accountID)
		return fmt.Errorf("account not found: %s", accountID)
	}

	if ctx.simulator != nil {
		ctx.simulator.Stop()
		logger.Info("[Logout] simulator stopped", "accountID", accountID)
	}
	if ctx.downloader != nil {
		ctx.downloader.Stop()
		logger.Info("[Logout] downloader stopped", "accountID", accountID)
	}
	if ctx.RealBot != nil {
		logger.Info("[Logout] dumping hot reload storage before logout", "accountID", accountID)
		ctx.RealBot.DumpHotReloadStorage()
	}
	if ctx.Bot != nil {
		logger.Info("[Logout] calling Bot.Logout()", "accountID", accountID)
		ctx.Bot.Logout()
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

	logger.Info("[Logout] completed", "account", accountID)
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

// SendText sends a text message via real WeChat bot.
func (m *Manager) SendText(accountID, conversationID, text string) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	_, err := ctx.RealBot.SendTextByUsername(conversationID, text)
	return err
}

// SendTextAndStore sends text and stores the SentMessage for revocation.
func (m *Manager) SendTextAndStore(accountID, conversationID, text string, dbMsgID int64) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	sentMsg, err := ctx.RealBot.SendTextByUsername(conversationID, text)
	if err != nil && strings.HasPrefix(conversationID, "@@") {
		// 群组 UserName 每次登录都会变，尝试从当前 session 的群列表里找同名群重试
		if newID, found := m.findCurrentGroupID(accountID, conversationID); found && newID != conversationID {
			logger.Info("Retrying send with new group UserName", "old", conversationID, "new", newID)
			sentMsg, err = ctx.RealBot.SendTextByUsername(newID, text)
			if err == nil {
				// 更新数据库里的群 id
				m.migrateGroupID(accountID, conversationID, newID)
			}
		}
	}
	if err == nil && sentMsg != nil {
		ctx.RealBot.StoreSentMessage(dbMsgID, sentMsg)
	}
	return err
}

// findCurrentGroupID 在当前 session 的群列表里，根据数据库里的旧 UserName 找对应的新 UserName（按 display_name 匹配）
func (m *Manager) findCurrentGroupID(accountID, oldGroupID string) (string, bool) {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok || ctx.RealBot == nil {
		return "", false
	}
	// 先从数据库查旧 id 对应的群名
	accDB, err := m.db.AccountDB(accountID)
	if err != nil {
		return "", false
	}
	var displayName string
	if err := accDB.QueryRow(`SELECT COALESCE(display_name,'') FROM conversations WHERE id = ?`, oldGroupID).Scan(&displayName); err != nil || displayName == "" {
		return "", false
	}
	// 从当前 bot session 的群列表中查找同名群
	groups, err := ctx.RealBot.Groups()
	if err != nil {
		return "", false
	}
	for _, g := range groups {
		if g.NickName == displayName {
			return g.UserName, true
		}
	}
	return "", false
}

// migrateGroupID 将数据库里旧群 UserName 的会话和消息迁移到新 UserName
func (m *Manager) migrateGroupID(accountID, oldID, newID string) {
	accDB, err := m.db.AccountDB(accountID)
	if err != nil {
		return
	}
	now := time.Now().Format(time.RFC3339)
	_, _ = accDB.Exec(`UPDATE messages SET conversation_id = ? WHERE conversation_id = ?`, newID, oldID)
	var isPinned, unreadCount int
	var lastMsg, lastMsgAt, draft, displayName string
	_ = accDB.QueryRow(`SELECT is_pinned, unread_count, COALESCE(last_message,''), COALESCE(last_message_at,''), COALESCE(draft,''), COALESCE(display_name,'') FROM conversations WHERE id = ?`, oldID).
		Scan(&isPinned, &unreadCount, &lastMsg, &lastMsgAt, &draft, &displayName)
	_, _ = accDB.Exec(`DELETE FROM conversations WHERE id = ?`, oldID)
	_, _ = accDB.Exec(
		`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, is_pinned, last_message, last_message_at, draft, updated_at) VALUES (?, ?, 'group', ?, ?, ?, ?, ?, ?)`,
		newID, displayName, unreadCount, isPinned, lastMsg, lastMsgAt, draft, now,
	)
	logger.Info("Migrated group to new UserName", "old", oldID, "new", newID, "name", displayName)
}

// SendImage sends an image via real WeChat bot.
func (m *Manager) SendImage(accountID, conversationID, imagePath string) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	_, err := ctx.RealBot.SendImageByUsername(conversationID, imagePath)
	return err
}

// SendFile sends a file via real WeChat bot.
func (m *Manager) SendFile(accountID, conversationID, filePath string) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	_, err := ctx.RealBot.SendFileByUsername(conversationID, filePath)
	return err
}

func (m *Manager) SendVideo(accountID, conversationID, videoPath string) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	_, err := ctx.RealBot.SendVideoByUsername(conversationID, videoPath)
	return err
}

func (m *Manager) AgreeFriendRequest(accountID, fromID string) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	return ctx.RealBot.AgreeFriendRequest(fromID)
}

func (m *Manager) InviteToGroup(accountID, groupID string, friendIDs []string) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	return ctx.RealBot.InviteToGroup(groupID, friendIDs)
}

func (m *Manager) FileHelperID(accountID string) string {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok || ctx.RealBot == nil {
		return "filehelper"
	}
	return ctx.RealBot.FileHelper()
}

// RevokeMessage revokes a message via openwechat.
func (m *Manager) RevokeMessage(accountID string, dbMsgID int64) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	return ctx.RealBot.RevokeMessage(dbMsgID)
}

// MarkAsRead marks the last message in a conversation as read via openwechat.
func (m *Manager) MarkAsRead(accountID, conversationID string) {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	if !ok || ctx.RealBot == nil || ctx.lastMsgPerConv == nil {
		m.mu.RUnlock()
		return
	}
	rawMsg, exists := ctx.lastMsgPerConv[conversationID]
	m.mu.RUnlock()
	if !exists || rawMsg == nil {
		return
	}
	if err := rawMsg.AsRead(); err != nil {
		logger.Debug("Failed to mark as read via openwechat", "conversation", conversationID, "err", err)
	}
}

// SetRemarkName sets a friend's remark name via openwechat.
func (m *Manager) SetRemarkName(accountID, friendUsername, remark string) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	return ctx.RealBot.SetRemarkName(friendUsername, remark)
}

// SendEmoticon sends an emoticon via openwechat.
func (m *Manager) SendEmoticon(accountID, conversationID, md5, filePath string) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	return ctx.RealBot.SendEmoticonByUsername(conversationID, md5, filePath)
}

// SaveAvatar downloads a contact's avatar.
func (m *Manager) SaveAvatar(accountID, contactUsername, savePath string) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	return ctx.RealBot.SaveAvatar(contactUsername, savePath)
}

// CreateGroup creates a new WeChat group.
func (m *Manager) CreateGroup(accountID, topic string, friendUsernames []string) (string, error) {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return "", fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return "", fmt.Errorf("not in real mode")
	}
	return ctx.RealBot.CreateGroup(topic, friendUsernames)
}

// PinContact pins or unpins a contact on the WeChat server.
func (m *Manager) PinContact(accountID, username string, pin bool) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	return ctx.RealBot.PinUser(username, pin)
}

// DumpHotReloadStorage saves hot reload session data for an account.
func (m *Manager) DumpHotReloadStorage(accountID string) error {
	m.mu.RLock()
	ctx, ok := m.accounts[accountID]
	m.mu.RUnlock()
	if !ok {
		return fmt.Errorf("account not found: %s", accountID)
	}
	if ctx.RealBot == nil {
		return nil
	}
	return ctx.RealBot.DumpHotReloadStorage()
}
