package account

import (
	"database/sql"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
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
	rows, err := m.db.MainDB().Query(
		`SELECT id, name, nickname, wxid FROM accounts WHERE status = 'online'`,
	)
	if err != nil {
		logger.Error("RestoreAccounts: query failed", "err", err)
		return
	}
	defer rows.Close()

	for rows.Next() {
		var id, name, nickname, wxid string
		if err := rows.Scan(&id, &name, &nickname, &wxid); err != nil {
			continue
		}
		// Mark as needing re-login; user or push-login will handle reconnection
		_, _ = m.db.MainDB().Exec(
			`UPDATE accounts SET status = 'reconnecting' WHERE id = ?`, id,
		)
		logger.Info("RestoreAccounts: real account marked for reconnection", "id", id, "name", name)

		go m.attemptAutoRelogin(id, name, nickname, wxid)
	}
}

func (m *Manager) attemptAutoRelogin(accountID, name, nickname, wxid string) {
	if !m.cfg.Login.PushLoginEnabled && !m.cfg.Login.HotLoginEnabled {
		logger.Info("Auto re-login disabled, account needs manual login", "id", accountID)
		return
	}

	logger.Info("Attempting auto re-login", "id", accountID)

	realBot := wechat.NewRealBot(m.cfg)

	accDB, err := m.db.AccountDB(accountID)
	if err != nil {
		logger.Error("Auto re-login: open account db failed", "id", accountID, "err", err)
		return
	}

	m.mu.RLock()
	server := m.server
	m.mu.RUnlock()

	m.setupRealBotCallbacks(realBot, accountID, name, accDB, server)

	if err := realBot.Login(); err != nil {
		logger.Warn("Auto re-login failed, account offline", "id", accountID, "err", err)
		_, _ = m.db.MainDB().Exec(`UPDATE accounts SET status = 'offline' WHERE id = ?`, accountID)
		if server != nil {
			server.BroadcastEvent("event.account_status", map[string]interface{}{
				"account_id": accountID,
				"status":     "offline",
			})
		}
	}
}

func (m *Manager) Login(name string) (accountID string, qrcodeURL string, err error) {
	if m.cfg.Testing.Enabled {
		return m.testLogin(name)
	}
	return m.realLogin(name)
}

func (m *Manager) realLogin(name string) (string, string, error) {
	accountID := fmt.Sprintf("acc_%d", time.Now().UnixMilli())

	_, err := m.db.MainDB().Exec(
		`INSERT OR IGNORE INTO accounts (id, name, nickname, wxid, status, created_at) VALUES (?, ?, '', '', 'logging_in', ?)`,
		accountID, name, time.Now().Format(time.RFC3339),
	)
	if err != nil {
		return "", "", fmt.Errorf("create account record: %w", err)
	}

	accDB, err := m.db.AccountDB(accountID)
	if err != nil {
		return "", "", fmt.Errorf("init account db: %w", err)
	}

	realBot := wechat.NewRealBot(m.cfg)

	qrcodeCh := make(chan string, 1)

	m.mu.RLock()
	server := m.server
	m.mu.RUnlock()

	realBot.OnQrCode = func(qrcodeURL string) {
		select {
		case qrcodeCh <- qrcodeURL:
		default:
		}
		if server != nil {
			server.BroadcastEvent("event.login_qrcode", map[string]interface{}{
				"account_id": accountID,
				"qrcode_url": qrcodeURL,
			})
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
	}

	m.mu.Lock()
	m.accounts[accountID] = ctx
	m.mu.Unlock()

	go func() {
		if err := realBot.Login(); err != nil {
			logger.Error("Real WeChat login failed", "err", err)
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
		}
	}()

	// Wait for QR code URL (with timeout)
	select {
	case url := <-qrcodeCh:
		return accountID, url, nil
	case <-time.After(30 * time.Second):
		// If push/hot login succeeds, no QR code is needed
		m.mu.RLock()
		status := ctx.Status
		m.mu.RUnlock()
		if status == "online" {
			return accountID, "", nil
		}
		return accountID, "", nil
	}
}

func (m *Manager) setupRealBotCallbacks(realBot *wechat.RealBot, accountID, name string, accDB *sql.DB, server BroadcastServer) {
	realBot.OnScanned = func() {
		if server != nil {
			server.BroadcastEvent("event.login_scanned", map[string]interface{}{
				"account_id": accountID,
			})
		}
	}

	realBot.OnConfirmed = func() {
		if server != nil {
			server.BroadcastEvent("event.login_confirmed", map[string]interface{}{
				"account_id": accountID,
			})
		}
	}

	realBot.OnLogin = func(user UserInfo) {
		m.mu.Lock()
		ctx, ok := m.accounts[accountID]
		if ok {
			ctx.Nickname = user.Nickname
			ctx.WxID = user.WxID
			ctx.Status = "online"
			ctx.RealBot = realBot
			ctx.Bot = realBot
		}
		m.mu.Unlock()

		_, _ = m.db.MainDB().Exec(
			`UPDATE accounts SET status = 'online', nickname = ?, wxid = ?, last_login_at = ? WHERE id = ?`,
			user.Nickname, user.WxID, time.Now().Format(time.RFC3339), accountID,
		)

		m.syncContactsAndGroups(realBot, accountID, accDB)

		if server != nil {
			server.BroadcastEvent("event.account_status", map[string]interface{}{
				"account_id": accountID,
				"status":     "online",
				"nickname":   user.Nickname,
				"wxid":       user.WxID,
			})
		}
		logger.Info("Real account logged in", "account", accountID, "nickname", user.Nickname)
	}

	realBot.OnLogout = func() {
		m.mu.Lock()
		if ctx, ok := m.accounts[accountID]; ok {
			ctx.Status = "offline"
			if ctx.downloader != nil {
				ctx.downloader.Stop()
			}
		}
		delete(m.accounts, accountID)
		m.mu.Unlock()

		_, _ = m.db.MainDB().Exec(`UPDATE accounts SET status = 'offline' WHERE id = ?`, accountID)

		if server != nil {
			server.BroadcastEvent("event.account_status", map[string]interface{}{
				"account_id": accountID,
				"status":     "offline",
			})
		}
		logger.Info("Real account logged out", "account", accountID)
	}

	realBot.OnMessage = func(msg *wechat.WeChatMessage) {
		m.handleRealMessage(accountID, accDB, msg, server)
	}

	realBot.OnFriendAdd = func(msg *openwechat.Message) {
		logger.Info("Friend add request received", "account", accountID)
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
			_, _ = accDB.Exec(
				`INSERT OR REPLACE INTO contacts (id, username, nickname, remark_name, avatar_url, signature, sex, province, city, type, updated_at)
				 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'friend', ?)`,
				f.UserName, f.UserName, f.NickName, remarkName, f.HeadImgUrl, f.Signature, f.Sex, f.Province, f.City, now,
			)
			_, _ = accDB.Exec(
				`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, updated_at) VALUES (?, ?, 'private', 0, ?)`,
				f.UserName, remarkName, now,
			)
		}
		logger.Info("Friends synced", "account", accountID, "count", len(friends))
	}

	groups, err := realBot.Groups()
	if err != nil {
		logger.Error("Failed to sync groups", "account", accountID, "err", err)
	} else {
		for _, g := range groups {
			_, _ = accDB.Exec(
				`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, updated_at) VALUES (?, ?, 'group', 0, ?)`,
				g.UserName, g.NickName, now,
			)
			_, _ = accDB.Exec(
				`UPDATE conversations SET display_name = ?, updated_at = ? WHERE id = ?`,
				g.NickName, now, g.UserName,
			)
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
			_, _ = accDB.Exec(
				`INSERT OR REPLACE INTO contacts (id, username, nickname, remark_name, avatar_url, type, updated_at)
				 VALUES (?, ?, ?, ?, ?, 'official', ?)`,
				mp.UserName, mp.UserName, mp.NickName, mp.NickName, mp.HeadImgUrl, now,
			)
		}
		logger.Info("Official accounts synced", "account", accountID, "count", len(mps))
	}
}

func (m *Manager) handleRealMessage(accountID string, accDB *sql.DB, msg *wechat.WeChatMessage, server BroadcastServer) {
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
	msgID, _ := result.LastInsertId()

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
		m.mu.RLock()
		accCtx, accOk := m.accounts[accountID]
		m.mu.RUnlock()
		if accOk {
			if accCtx.lastMsgPerConv == nil {
				accCtx.lastMsgPerConv = make(map[string]*openwechat.Message)
			}
			accCtx.lastMsgPerConv[conversationID] = msg.RawMsg
		}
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
				"id":              conversationID,
				"display_name":    displayName,
				"last_message":    displayContent,
				"last_message_at": now,
				"unread_count":    unreadCount,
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
	m.mu.Lock()
	ctx, ok := m.accounts[accountID]
	if !ok {
		m.mu.Unlock()
		return fmt.Errorf("account not found: %s", accountID)
	}

	if ctx.simulator != nil {
		ctx.simulator.Stop()
	}
	if ctx.downloader != nil {
		ctx.downloader.Stop()
	}
	if ctx.Bot != nil {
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
	if err == nil && sentMsg != nil {
		ctx.RealBot.StoreSentMessage(dbMsgID, sentMsg)
	}
	return err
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
	m.mu.RUnlock()
	if !ok || ctx.RealBot == nil {
		return
	}
	if ctx.lastMsgPerConv == nil {
		return
	}
	rawMsg, exists := ctx.lastMsgPerConv[conversationID]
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
