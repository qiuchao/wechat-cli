package api

import (
	"encoding/json"
	"fmt"
	"html"
	"sort"
	"strings"
	"time"

	"github.com/qiuchao/wechat-cli/daemon/account"
	"github.com/qiuchao/wechat-cli/daemon/config"
	"github.com/qiuchao/wechat-cli/daemon/logger"
	"github.com/qiuchao/wechat-cli/daemon/storage"
	"github.com/qiuchao/wechat-cli/daemon/wechat"
)

type Handler struct {
	accountMgr *account.Manager
	db         *storage.DBManager
	cfg        *config.Config
}

func NewHandler(accountMgr *account.Manager, db *storage.DBManager, cfg *config.Config) *Handler {
	return &Handler{
		accountMgr: accountMgr,
		db:         db,
		cfg:        cfg,
	}
}

func (h *Handler) HandleRequest(client *Client, req *Request) *Response {
	switch req.Method {
	case "ping":
		return h.handlePing(req)
	case "account.login":
		return h.handleAccountLogin(req)
	case "account.logout":
		return h.handleAccountLogout(req)
	case "account.list":
		return h.handleAccountList(req)
	case "conversation.list":
		return h.handleConversationList(req)
	case "conversation.messages":
		return h.handleConversationMessages(req)
	case "message.send_text":
		return h.handleSendText(req, client)
	case "message.revoke":
		return h.handleRevokeMessage(req)
	case "message.export":
		return h.handleMessageExport(req)
	case "message.search":
		return h.handleMessageSearch(req)
	case "conversation.mark_read":
		return h.handleMarkRead(req)
	case "conversation.save_draft":
		return h.handleSaveDraft(req)
	case "contact.list":
		return h.handleContactList(req)
	case "contact.sync":
		return h.handleContactSync(req)
	case "contact.members":
		return h.handleContactMembers(req)
	case "contact.set_remark":
		return h.handleContactSetRemark(req)
	case "message.send_image":
		return h.handleSendMedia(req, "image")
	case "message.send_file":
		return h.handleSendMedia(req, "file")
	case "message.retry":
		return h.handleRetryMessage(req, client)
	case "conversation.pin":
		return h.handleConversationPin(req)
	case "conversation.mute":
		return h.handleConversationMute(req)
	case "friend_request.list":
		return h.handleFriendRequestList(req)
	case "friend_request.agree":
		return h.handleFriendRequestAgree(req)
	case "friend_request.reject":
		return h.handleFriendRequestReject(req)
	case "auto_reply.list":
		return h.handleAutoReplyList(req)
	case "auto_reply.add":
		return h.handleAutoReplyAdd(req)
	case "auto_reply.delete":
		return h.handleAutoReplyDelete(req)
	case "auto_reply.toggle":
		return h.handleAutoReplyToggle(req)
	case "conversation.info":
		return h.handleConversationInfo(req)
	case "contact.group_members_full":
		return h.handleGroupMembersFull(req)
	case "dnd.get":
		return h.handleDndGet(req)
	case "dnd.set":
		return h.handleDndSet(req)
	case "login.config":
		return h.handleLoginConfig(req)
	case "account.switch":
		return h.handleAccountSwitch(req)
	case "message.send_video":
		return h.handleSendMedia(req, "video")
	case "group.invite":
		return h.handleGroupInvite(req)
	case "notification.get":
		return h.handleNotificationGet(req)
	case "notification.set":
		return h.handleNotificationSet(req)
	case "message.batch_send":
		return h.handleBatchSend(req)
	case "message.send_emoticon":
		return h.handleSendEmoticon(req)
	case "contact.save_avatar":
		return h.handleSaveAvatar(req)
	case "group.create":
		return h.handleGroupCreate(req)
	case "contact.pin":
		return h.handleContactPin(req)
	case "emoji.list":
		return h.handleEmojiList(req)
	case "session.dump":
		return h.handleSessionDump(req)
	case "conversation.delete":
		return h.handleConversationDelete(req)
	default:
		return NewErrorResponse(req.ID, -32601, fmt.Sprintf("Method not found: %s", req.Method))
	}
}

func (h *Handler) handlePing(req *Request) *Response {
	return NewResponse(req.ID, map[string]string{"message": "pong"})
}

func (h *Handler) handleAccountLogin(req *Request) *Response {
	var params struct {
		Name string `json:"name"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.Name == "" {
		params.Name = "default"
	}

	logger.Info("[RPC] account.login", "name", params.Name)
	accountID, qrcodeURL, err := h.accountMgr.Login(params.Name)
	if err != nil {
		logger.Error("[RPC] account.login failed", "name", params.Name, "err", err)
		return NewErrorResponse(req.ID, -32000, "Login failed: "+err.Error())
	}

	logger.Info("[RPC] account.login response", "accountID", accountID, "hasQR", qrcodeURL != "")
	return NewResponse(req.ID, map[string]interface{}{
		"account_id": accountID,
		"qrcode_url": qrcodeURL,
	})
}

func (h *Handler) handleAccountLogout(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id is required")
	}

	logger.Info("[RPC] account.logout", "accountID", params.AccountID)
	if err := h.accountMgr.Logout(params.AccountID); err != nil {
		logger.Error("[RPC] account.logout failed", "accountID", params.AccountID, "err", err)
		return NewErrorResponse(req.ID, -32000, "Logout failed: "+err.Error())
	}

	logger.Info("[RPC] account.logout completed", "accountID", params.AccountID)
	return NewResponse(req.ID, map[string]interface{}{})
}

func (h *Handler) handleAccountList(req *Request) *Response {
	accounts := h.accountMgr.ListAccounts()
	if accounts == nil {
		accounts = []account.AccountInfo{}
	}
	logger.Info("[RPC] account.list", "count", len(accounts))
	return NewResponse(req.ID, map[string]interface{}{
		"accounts": accounts,
	})
}

func (h *Handler) handleConversationList(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id is required")
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	// 会话列表：含 conversations 表中的行，且满足「有预览/未读/草稿/置顶」**或** messages 里仍有记录（避免 c.last_message 空导致整段历史从列表消失）
	rows, err := accDB.Query(
		`SELECT c.id,
		        COALESCE(
		            NULLIF(TRIM(COALESCE(ct.remark_name,'')),''),
		            CASE WHEN TRIM(COALESCE(c.display_name,'')) != '' AND INSTR(c.display_name,'<?xml') = 0
		                 THEN c.display_name ELSE NULL END,
		            NULLIF(TRIM(COALESCE(ct.nickname,'')),''),
		            c.id),
		        COALESCE(NULLIF(ct.type,''), c.type),
		        COALESCE(NULLIF(TRIM(COALESCE(c.last_message,'')), ''), COALESCE(lm.content, ''), ''),
		        COALESCE(NULLIF(TRIM(COALESCE(c.last_message_at,'')), ''), COALESCE(lm.created_at, ''), ''),
		        c.unread_count,
		        c.is_pinned,
		        COALESCE(c.is_muted, 0),
		        COALESCE(c.draft, ''),
		        COALESCE(c.updated_at, ''),
		        COALESCE(lm.sender_name, ''),
		        COALESCE(lm.is_from_self, 0)
		 FROM conversations c
		 LEFT JOIN contacts ct ON ct.id = c.id
		 LEFT JOIN messages lm ON lm.id = (
		     SELECT id FROM messages WHERE conversation_id = c.id ORDER BY id DESC LIMIT 1
		 )
		 WHERE (c.last_message IS NOT NULL AND TRIM(c.last_message) != '')
		    OR c.unread_count > 0
		    OR (TRIM(COALESCE(c.draft,'')) != '')
		    OR COALESCE(c.is_pinned, 0) != 0
		    OR EXISTS (SELECT 1 FROM messages m WHERE m.conversation_id = c.id LIMIT 1)`,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Query error: "+err.Error())
	}

	seen := make(map[string]struct{})
	var conversations []map[string]interface{}
	appendRow := func(id, displayName, convType, lastMsg, lastMsgAt, draft, updatedAt, lastSenderName string, unreadCount, isPinned, isMuted, lastIsFromSelf int) {
		if _, ok := seen[id]; ok {
			return
		}
		seen[id] = struct{}{}
		conversations = append(conversations, map[string]interface{}{
			"id":                 id,
			"display_name":       displayName,
			"type":               convType,
			"last_message":       lastMsg,
			"last_message_at":    lastMsgAt,
			"unread_count":       unreadCount,
			"is_pinned":          isPinned == 1,
			"is_muted":           isMuted == 1,
			"draft":              draft,
			"updated_at":         updatedAt,
			"last_sender_name":   lastSenderName,
			"last_is_from_self":  lastIsFromSelf == 1,
		})
	}

	for rows.Next() {
		var id, displayName, convType, lastMsg, lastMsgAt, draft, updatedAt, lastSenderName string
		var unreadCount, isPinned, isMuted, lastIsFromSelf int
		if err := rows.Scan(&id, &displayName, &convType, &lastMsg, &lastMsgAt, &unreadCount, &isPinned, &isMuted, &draft, &updatedAt, &lastSenderName, &lastIsFromSelf); err != nil {
			logger.Error("Failed to scan conversation", "err", err)
			continue
		}
		appendRow(id, displayName, convType, lastMsg, lastMsgAt, draft, updatedAt, lastSenderName, unreadCount, isPinned, isMuted, lastIsFromSelf)
	}
	rows.Close()

	// 仅有 messages、无 conversations 行的「悬空」会话（多为历史 room id 迁移/合并遗留），否则 TUI 永远无法点进加载记录
	// display_name 只从 contacts 表取昵称/备注，找不到时用 conversation_id 自身（不用消息内容，避免 XML 被当作群名）
	orphanRows, err := accDB.Query(
		`SELECT o.conversation_id,
		        COALESCE(NULLIF(TRIM(COALESCE(ct.remark_name,'')),''),
		                 NULLIF(TRIM(COALESCE(ct.nickname,'')),''),
		                 o.conversation_id),
		        COALESCE(NULLIF(ct.type,''), CASE WHEN o.conversation_id LIKE '@@%' THEN 'group' ELSE 'private' END),
		        COALESCE(lm.content, ''),
		        COALESCE(lm.created_at, ''),
		        0,
		        0,
		        0,
		        '',
		        COALESCE(lm.created_at, ''),
		        COALESCE(lm.sender_name, ''),
		        COALESCE(lm.is_from_self, 0)
		 FROM (
		     SELECT DISTINCT m.conversation_id
		     FROM messages m
		     LEFT JOIN conversations c ON c.id = m.conversation_id
		     WHERE c.id IS NULL
		 ) o
		 LEFT JOIN contacts ct ON ct.id = o.conversation_id
		 JOIN messages lm ON lm.id = (
		     SELECT id FROM messages WHERE conversation_id = o.conversation_id ORDER BY id DESC LIMIT 1
		 )`,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Query error (orphan conversations): "+err.Error())
	}
	defer orphanRows.Close()
	for orphanRows.Next() {
		var id, displayName, convType, lastMsg, lastMsgAt, draft, updatedAt, lastSenderName string
		var unreadCount, isPinned, isMuted, lastIsFromSelf int
		if err := orphanRows.Scan(&id, &displayName, &convType, &lastMsg, &lastMsgAt, &unreadCount, &isPinned, &isMuted, &draft, &updatedAt, &lastSenderName, &lastIsFromSelf); err != nil {
			logger.Error("Failed to scan orphan conversation", "err", err)
			continue
		}
		appendRow(id, displayName, convType, lastMsg, lastMsgAt, draft, updatedAt, lastSenderName, unreadCount, isPinned, isMuted, lastIsFromSelf)
	}

	sort.Slice(conversations, func(i, j int) bool {
		pi, _ := conversations[i]["is_pinned"].(bool)
		pj, _ := conversations[j]["is_pinned"].(bool)
		if pi != pj {
			return pi && !pj
		}
		ti, _ := conversations[i]["last_message_at"].(string)
		tj, _ := conversations[j]["last_message_at"].(string)
		return ti > tj
	})

	if conversations == nil {
		conversations = []map[string]interface{}{}
	}

	return NewResponse(req.ID, map[string]interface{}{
		"conversations": conversations,
	})
}

func (h *Handler) handleConversationMessages(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		Limit          int    `json:"limit"`
		BeforeID       int    `json:"before_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and conversation_id are required")
	}
	if params.Limit <= 0 || params.Limit > 200 {
		params.Limit = 50
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	// JOIN contacts 以优先使用备注名（remark_name）显示发送者
	const msgSelectCols = `m.id, m.conversation_id, m.sender_id,
		COALESCE(NULLIF(ct.remark_name,''), m.sender_name),
		m.msg_type, COALESCE(m.content, ''), COALESCE(m.media_url, ''), COALESCE(m.media_local_path, ''),
		COALESCE(m.reply_to_id, 0), m.is_from_self, m.is_revoked,
		COALESCE(m.original_content, ''), COALESCE(m.extra_data, ''), m.send_status, m.created_at`

	var query string
	var args []interface{}

	if params.BeforeID > 0 {
		query = `SELECT ` + msgSelectCols + `
				 FROM messages m LEFT JOIN contacts ct ON ct.id = m.sender_id
				 WHERE m.conversation_id = ? AND m.id < ? ORDER BY m.id DESC LIMIT ?`
		args = []interface{}{params.ConversationID, params.BeforeID, params.Limit}
	} else {
		query = `SELECT ` + msgSelectCols + `
				 FROM messages m LEFT JOIN contacts ct ON ct.id = m.sender_id
				 WHERE m.conversation_id = ? ORDER BY m.id DESC LIMIT ?`
		args = []interface{}{params.ConversationID, params.Limit}
	}

	rows, err := accDB.Query(query, args...)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Query error: "+err.Error())
	}
	defer rows.Close()

	var messages []map[string]interface{}
	for rows.Next() {
		var (
			id, replyToID                                                              int
			conversationID, senderID, senderName, msgType, content                   string
			mediaURL, mediaLocalPath, originalContent, extraData, sendStatus, createdAtStr string
			isFromSelf, isRevoked                                                     int
		)
		if err := rows.Scan(&id, &conversationID, &senderID, &senderName, &msgType, &content, &mediaURL, &mediaLocalPath, &replyToID, &isFromSelf, &isRevoked, &originalContent, &extraData, &sendStatus, &createdAtStr); err != nil {
			logger.Error("Failed to scan message", "err", err)
			continue
		}
		m := map[string]interface{}{
			"id":               id,
			"conversation_id":  conversationID,
			"sender_id":        senderID,
			"sender_name":      senderName,
			"msg_type":         msgType,
			"content":          content,
			"media_url":        mediaURL,
			"media_local_path": mediaLocalPath,
			"reply_to_id":      replyToID,
			"is_from_self":     isFromSelf == 1,
			"is_revoked":       isRevoked == 1,
			"original_content": originalContent,
			"extra_data":       extraData,
			"send_status":      sendStatus,
			"created_at":       createdAtStr,
		}
		// 查询被引用消息的内容快照，发送者优先用备注名
		if replyToID > 0 {
			var replyContent, replySender string
			_ = accDB.QueryRow(
				`SELECT COALESCE(msg.content,''),
				        COALESCE(NULLIF(ct.remark_name,''), NULLIF(msg.sender_name,''), msg.sender_id)
				 FROM messages msg
				 LEFT JOIN contacts ct ON ct.id = msg.sender_id
				 WHERE msg.id = ?`,
				replyToID,
			).Scan(&replyContent, &replySender)
			m["reply_to_content"] = replyContent
			m["reply_to_sender"] = replySender
		}
		messages = append(messages, m)
	}

	if messages == nil {
		messages = []map[string]interface{}{}
	}

	return NewResponse(req.ID, map[string]interface{}{
		"messages": messages,
	})
}

func (h *Handler) handleSendText(req *Request, client *Client) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		Content        string `json:"content"`
		ReplyToID      int64  `json:"reply_to_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" || params.Content == "" {
		return NewErrorResponse(req.ID, -32602, "account_id, conversation_id, and content are required")
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	now := time.Now().Format(time.RFC3339)

	var replyToID *int64
	if params.ReplyToID > 0 {
		replyToID = &params.ReplyToID
	}

	senderID := "mock_self"
	senderName := "我"
	if !h.cfg.Testing.Enabled {
		if acc, ok := h.accountMgr.GetAccount(params.AccountID); ok {
			senderID = acc.WxID
			senderName = acc.Nickname
		}
	}

	result, err := accDB.Exec(
		`INSERT INTO messages (conversation_id, sender_id, sender_name, msg_type, content, reply_to_id, is_from_self, send_status, created_at) VALUES (?, ?, ?, 'text', ?, ?, 1, 'sent', ?)`,
		params.ConversationID, senderID, senderName, params.Content, replyToID, now,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Insert message failed: "+err.Error())
	}

	msgID, _ := result.LastInsertId()

	// In real mode, send via WeChat protocol and store for revocation
	if !h.cfg.Testing.Enabled {
		if err := h.accountMgr.SendTextAndStore(params.AccountID, params.ConversationID, params.Content, msgID); err != nil {
			_, _ = accDB.Exec(`UPDATE messages SET send_status = 'failed' WHERE id = ?`, msgID)
			return NewErrorResponse(req.ID, -32000, "Send text via WeChat failed: "+err.Error())
		}
	}

	// 确保会话记录存在（对没有聊天记录的新好友，从 contacts 表读取名字创建会话）
	var existingCount int
	_ = accDB.QueryRow(`SELECT COUNT(*) FROM conversations WHERE id = ?`, params.ConversationID).Scan(&existingCount)
	if existingCount == 0 {
		var contactName, contactType string
		err := accDB.QueryRow(
			`SELECT COALESCE(NULLIF(remark_name,''), NULLIF(nickname,''), id), COALESCE(type,'private') FROM contacts WHERE id = ?`,
			params.ConversationID,
		).Scan(&contactName, &contactType)
		if err != nil {
			contactName = params.ConversationID
			contactType = "private"
		}
		_, _ = accDB.Exec(
			`INSERT OR IGNORE INTO conversations (id, display_name, type, unread_count, last_message, last_message_at, updated_at) VALUES (?, ?, ?, 0, ?, ?, ?)`,
			params.ConversationID, contactName, contactType, params.Content, now, now,
		)
	}

	_, _ = accDB.Exec(
		`UPDATE conversations SET last_message = ?, last_message_at = ?, updated_at = ? WHERE id = ?`,
		params.Content, now, now, params.ConversationID,
	)

	// 广播会话更新事件，让 TUI 实时更新会话列表（包括转发到其他会话的情况）
	if client != nil {
		var convDisplayName, convType string
		var unreadCount, isPinned int
		_ = accDB.QueryRow(
			`SELECT COALESCE(display_name,''), COALESCE(type,''), unread_count, is_pinned FROM conversations WHERE id = ?`,
			params.ConversationID,
		).Scan(&convDisplayName, &convType, &unreadCount, &isPinned)
		client.SendEvent("event.conversation_updated", map[string]interface{}{
			"conversation": map[string]interface{}{
				"id":              params.ConversationID,
				"display_name":    convDisplayName,
				"type":            convType,
				"last_message":    params.Content,
				"last_message_at": now,
				"unread_count":    unreadCount,
				"is_pinned":       isPinned == 1,
			},
		})
	}

	logger.Debug("Message sent", "account", params.AccountID, "conversation", params.ConversationID, "msg_id", msgID)

	return NewResponse(req.ID, map[string]interface{}{
		"message_id": msgID,
	})
}

func (h *Handler) handleRevokeMessage(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		MessageID int64  `json:"message_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.MessageID == 0 {
		return NewErrorResponse(req.ID, -32602, "account_id and message_id are required")
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	// 先检查消息是否存在且是自己发的，同时取得 content 以便更新 FTS 索引
	var originalContent string
	var msgExists int
	_ = accDB.QueryRow(`SELECT 1, COALESCE(content,'') FROM messages WHERE id = ? AND is_from_self = 1`, params.MessageID).Scan(&msgExists, &originalContent)
	if msgExists == 0 {
		// 消息不存在或不是自己发的
		return NewErrorResponse(req.ID, -32000, "Message not found or not yours")
	}

	// 临时删除 FTS 相关 trigger，避免 UPDATE 触发时 fts5 表不存在报错
	_, _ = accDB.Exec(`DROP TRIGGER IF EXISTS messages_au`)
	_, _ = accDB.Exec(`DROP TRIGGER IF EXISTS messages_ai`)

	result, err := accDB.Exec(
		`UPDATE messages SET is_revoked = 1, original_content = content, content = '' WHERE id = ? AND is_from_self = 1`,
		params.MessageID,
	)

	// 重建 trigger（仅当 fts5 表存在时）
	var hasFts int
	_ = accDB.QueryRow(`SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='messages_fts'`).Scan(&hasFts)
	if hasFts > 0 {
		_, _ = accDB.Exec(`CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
			INSERT INTO messages_fts(rowid, content) VALUES (new.id, COALESCE(new.content, ''));
		END`)
		_, _ = accDB.Exec(`CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE ON messages BEGIN
			INSERT INTO messages_fts(messages_fts, rowid, content) VALUES('delete', old.id, COALESCE(old.content, ''));
			INSERT INTO messages_fts(rowid, content) VALUES (new.id, COALESCE(new.content, ''));
		END`)
	}

	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Revoke failed: "+err.Error())
	}

	rows, _ := result.RowsAffected()
	if rows == 0 {
		return NewErrorResponse(req.ID, -32000, "Message not found or not yours")
	}

	// 手动更新 FTS 索引（忽略 fts5 不可用的情况）
	_, _ = accDB.Exec(`INSERT OR IGNORE INTO messages_fts(messages_fts, rowid, content) VALUES('delete', ?, ?)`, params.MessageID, originalContent)
	_, _ = accDB.Exec(`INSERT OR IGNORE INTO messages_fts(rowid, content) VALUES (?, '')`, params.MessageID)

	// Real openwechat: attempt to revoke on WeChat server
	if !h.accountMgr.IsTestMode() {
		if err := h.accountMgr.RevokeMessage(params.AccountID, params.MessageID); err != nil {
			logger.Warn("Real revoke failed", "msg_id", params.MessageID, "err", err)
		} else {
			logger.Info("Real revoke succeeded", "msg_id", params.MessageID)
		}
	}

	logger.Debug("Message revoked", "account", params.AccountID, "msg_id", params.MessageID)
	return NewResponse(req.ID, map[string]interface{}{})
}

func (h *Handler) handleMessageSearch(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		Query          string `json:"query"`
		SenderID       string `json:"sender_id"`
		MsgType        string `json:"msg_type"`
		DateFrom       string `json:"date_from"`
		DateTo         string `json:"date_to"`
		Limit          int    `json:"limit"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id is required")
	}
	if params.Query == "" && params.MsgType == "" && params.DateFrom == "" && params.DateTo == "" && params.SenderID == "" && params.ConversationID == "" {
		return NewErrorResponse(req.ID, -32602, "at least one filter (query, msg_type, date_from, sender_id, conversation_id) is required")
	}
	if params.Limit <= 0 || params.Limit > 200 {
		params.Limit = 50
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	selectCols := `m.id, m.conversation_id, m.sender_id,
	               COALESCE(NULLIF(ct.remark_name,''), m.sender_name), m.msg_type,
	               COALESCE(m.content,''), m.is_from_self, m.is_revoked, m.created_at`

	var (
		sqlStr string
		args   []interface{}
	)

	if params.Query != "" {
		// 检测 FTS5 是否可用
		var ftsCount int
		_ = accDB.QueryRow(`SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='messages_fts'`).Scan(&ftsCount)
		useFTS := ftsCount > 0

		if useFTS {
			if params.ConversationID != "" {
				sqlStr = fmt.Sprintf(
					`SELECT %s FROM messages_fts f
					 JOIN messages m ON m.id = f.rowid
					 LEFT JOIN contacts ct ON ct.id = m.sender_id
					 WHERE f.content MATCH ? AND m.conversation_id = ?`, selectCols)
				args = []interface{}{params.Query, params.ConversationID}
			} else {
				sqlStr = fmt.Sprintf(
					`SELECT %s FROM messages_fts f
					 JOIN messages m ON m.id = f.rowid
					 LEFT JOIN contacts ct ON ct.id = m.sender_id
					 WHERE f.content MATCH ?`, selectCols)
				args = []interface{}{params.Query}
			}
		} else {
			likeQuery := "%" + strings.ReplaceAll(params.Query, "%", "\\%") + "%"
			if params.ConversationID != "" {
				sqlStr = fmt.Sprintf(
					`SELECT %s FROM messages m
					 LEFT JOIN contacts ct ON ct.id = m.sender_id
					 WHERE m.content LIKE ? ESCAPE '\' AND m.conversation_id = ?`, selectCols)
				args = []interface{}{likeQuery, params.ConversationID}
			} else {
				sqlStr = fmt.Sprintf(
					`SELECT %s FROM messages m
					 LEFT JOIN contacts ct ON ct.id = m.sender_id
					 WHERE m.content LIKE ? ESCAPE '\'`, selectCols)
				args = []interface{}{likeQuery}
			}
		}
	} else {
		// No text query — use filter-only mode
		sqlStr = fmt.Sprintf(`SELECT %s FROM messages m LEFT JOIN contacts ct ON ct.id = m.sender_id WHERE 1=1`, selectCols)
		if params.ConversationID != "" {
			sqlStr += " AND m.conversation_id = ?"
			args = append(args, params.ConversationID)
		}
	}

	if params.SenderID != "" {
		sqlStr += " AND m.sender_id = ?"
		args = append(args, params.SenderID)
	}
	if params.MsgType != "" {
		sqlStr += " AND m.msg_type = ?"
		args = append(args, params.MsgType)
	}
	if params.DateFrom != "" {
		sqlStr += " AND m.created_at >= ?"
		args = append(args, params.DateFrom)
	}
	if params.DateTo != "" {
		sqlStr += " AND m.created_at <= ?"
		args = append(args, params.DateTo)
	}
	sqlStr += " ORDER BY m.id DESC LIMIT ?"
	args = append(args, params.Limit)

	rows, queryErr := accDB.Query(sqlStr, args...)
	if queryErr != nil {
		return NewErrorResponse(req.ID, -32000, "Search error: "+queryErr.Error())
	}
	defer rows.Close()

	var messages []map[string]interface{}
	for rows.Next() {
		var (
			id             int
			conversationID string
			senderID       string
			senderName     string
			msgType        string
			content        string
			isFromSelf     int
			isRevoked      int
			createdAt      string
		)
		if err := rows.Scan(&id, &conversationID, &senderID, &senderName, &msgType, &content, &isFromSelf, &isRevoked, &createdAt); err != nil {
			continue
		}
		messages = append(messages, map[string]interface{}{
			"id":              id,
			"conversation_id": conversationID,
			"sender_id":       senderID,
			"sender_name":     senderName,
			"msg_type":        msgType,
			"content":         content,
			"is_from_self":    isFromSelf == 1,
			"is_revoked":      isRevoked == 1,
			"created_at":      createdAt,
		})
	}

	if messages == nil {
		messages = []map[string]interface{}{}
	}
	return NewResponse(req.ID, map[string]interface{}{"messages": messages})
}

func (h *Handler) handleMarkRead(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and conversation_id are required")
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	_, _ = accDB.Exec(
		`UPDATE conversations SET unread_count = 0 WHERE id = ?`,
		params.ConversationID,
	)

	// Real openwechat: mark as read on WeChat server
	if !h.accountMgr.IsTestMode() {
		h.accountMgr.MarkAsRead(params.AccountID, params.ConversationID)
	}

	return NewResponse(req.ID, map[string]interface{}{})
}

func (h *Handler) handleSaveDraft(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		Draft          string `json:"draft"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and conversation_id are required")
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	_, _ = accDB.Exec(
		`UPDATE conversations SET draft = ? WHERE id = ?`,
		params.Draft, params.ConversationID,
	)
	return NewResponse(req.ID, map[string]interface{}{})
}

func (h *Handler) handleContactList(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id is required")
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	// 查询 contacts 表（好友 + 公众号）
	rows, err := accDB.Query(
		`SELECT id, COALESCE(username, ''), COALESCE(nickname, ''), COALESCE(remark_name, ''), COALESCE(avatar_url, ''),
		        COALESCE(type, ''), COALESCE(signature, ''), COALESCE(sex, 0), COALESCE(province, ''), COALESCE(city, ''),
		        COALESCE(country, ''), COALESCE(star, 0), COALESCE(updated_at, '')
		 FROM contacts ORDER BY nickname`,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Query error: "+err.Error())
	}
	defer rows.Close()

	var contacts []map[string]interface{}
	for rows.Next() {
		var id, username, nickname, remarkName, avatarURL, contactType, signature, province, city, country, updatedAt string
		var sex, star int
		if err := rows.Scan(&id, &username, &nickname, &remarkName, &avatarURL, &contactType, &signature,
			&sex, &province, &city, &country, &star, &updatedAt); err != nil {
			logger.Error("Failed to scan contact", "err", err)
			continue
		}
		contacts = append(contacts, map[string]interface{}{
			"id":          id,
			"username":    username,
			"nickname":    nickname,
			"remark_name": remarkName,
			"avatar_url":  avatarURL,
			"type":        contactType,
			"signature":   signature,
			"sex":         sex,
			"province":    province,
			"city":        city,
			"country":     country,
			"star":        star == 1,
			"updated_at":  updatedAt,
		})
	}
	rows.Close()

	// 群组仅来自 contacts（登录同步时写入），不再合并 conversations，避免已退群/脏数据重复出现

	if contacts == nil {
		contacts = []map[string]interface{}{}
	}

	return NewResponse(req.ID, map[string]interface{}{
		"contacts": contacts,
	})
}

func (h *Handler) handleContactSync(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id is required")
	}
	if err := h.accountMgr.SyncContactsFromWeChat(params.AccountID); err != nil {
		return NewErrorResponse(req.ID, -32000, err.Error())
	}
	return NewResponse(req.ID, map[string]interface{}{"ok": true})
}

func (h *Handler) handleMessageExport(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		Format         string `json:"format"`
		DateFrom       string `json:"date_from"`
		DateTo         string `json:"date_to"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and conversation_id are required")
	}
	if params.Format == "" {
		params.Format = "json"
	}
	if params.Format != "json" && params.Format != "html" && params.Format != "csv" {
		return NewErrorResponse(req.ID, -32602, "format must be json, html, or csv")
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	// 获取会话信息
	var convName string
	_ = accDB.QueryRow(`SELECT display_name FROM conversations WHERE id = ?`, params.ConversationID).Scan(&convName)
	if convName == "" {
		convName = params.ConversationID
	}

	exportQuery := `SELECT id, sender_id, sender_name, msg_type, COALESCE(content,''), is_from_self, is_revoked, COALESCE(original_content,''), created_at
		 FROM messages WHERE conversation_id = ?`
	exportArgs := []interface{}{params.ConversationID}
	if params.DateFrom != "" {
		exportQuery += " AND created_at >= ?"
		exportArgs = append(exportArgs, params.DateFrom)
	}
	if params.DateTo != "" {
		exportQuery += " AND created_at <= ?"
		exportArgs = append(exportArgs, params.DateTo)
	}
	exportQuery += " ORDER BY id ASC"
	rows, err := accDB.Query(exportQuery, exportArgs...)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Query error: "+err.Error())
	}
	defer rows.Close()

	var msgs []exportMsg
	for rows.Next() {
		var (
			m          exportMsg
			isFromSelf int
			isRevoked  int
		)
		if err := rows.Scan(&m.ID, &m.SenderID, &m.SenderName, &m.MsgType, &m.Content, &isFromSelf, &isRevoked, &m.OriginalContent, &m.CreatedAt); err != nil {
			continue
		}
		m.IsFromSelf = isFromSelf == 1
		m.IsRevoked = isRevoked == 1
		msgs = append(msgs, m)
	}

	switch params.Format {
	case "html":
		content := buildHTMLExport(convName, msgs)
		return NewResponse(req.ID, map[string]interface{}{
			"format":  "html",
			"name":    convName,
			"content": content,
			"count":   len(msgs),
		})
	case "csv":
		content := buildCSVExport(msgs)
		return NewResponse(req.ID, map[string]interface{}{
			"format":  "csv",
			"name":    convName,
			"content": content,
			"count":   len(msgs),
		})
	default:
		data, _ := json.MarshalIndent(map[string]interface{}{
			"conversation": convName,
			"exported_at":  time.Now().Format(time.RFC3339),
			"messages":     msgs,
		}, "", "  ")
		return NewResponse(req.ID, map[string]interface{}{
			"format":  "json",
			"name":    convName,
			"content": string(data),
			"count":   len(msgs),
		})
	}
}

func buildCSVExport(msgs []exportMsg) string {
	var sb strings.Builder
	sb.WriteString("id,sender_id,sender_name,msg_type,content,is_from_self,is_revoked,created_at\n")
	for _, m := range msgs {
		content := strings.ReplaceAll(m.Content, "\"", "\"\"")
		senderName := strings.ReplaceAll(m.SenderName, "\"", "\"\"")
		fromSelf := "0"
		if m.IsFromSelf {
			fromSelf = "1"
		}
		revoked := "0"
		if m.IsRevoked {
			revoked = "1"
		}
		sb.WriteString(fmt.Sprintf("%d,\"%s\",\"%s\",\"%s\",\"%s\",%s,%s,\"%s\"\n",
			m.ID, m.SenderID, senderName, m.MsgType, content, fromSelf, revoked, m.CreatedAt,
		))
	}
	return sb.String()
}

type exportMsg struct {
	ID              int    `json:"id"`
	SenderID        string `json:"sender_id"`
	SenderName      string `json:"sender_name"`
	MsgType         string `json:"msg_type"`
	Content         string `json:"content"`
	IsFromSelf      bool   `json:"is_from_self"`
	IsRevoked       bool   `json:"is_revoked"`
	OriginalContent string `json:"original_content,omitempty"`
	CreatedAt       string `json:"created_at"`
}

func buildHTMLExport(convName string, msgs []exportMsg) string {
	var sb strings.Builder
	sb.WriteString(`<!DOCTYPE html><html lang="zh"><head><meta charset="UTF-8">`)
	sb.WriteString(`<title>` + html.EscapeString(convName) + `</title>`)
	sb.WriteString(`<style>
body{font-family:"PingFang SC","Microsoft YaHei",sans-serif;background:#f5f5f5;margin:0;padding:20px}
h1{color:#333;border-bottom:2px solid #07c160;padding-bottom:8px}
.msg{display:flex;margin:8px 0;gap:10px}
.msg.self{flex-direction:row-reverse}
.bubble{max-width:60%;padding:8px 12px;border-radius:10px;background:#fff;box-shadow:0 1px 2px rgba(0,0,0,.1);word-break:break-word}
.msg.self .bubble{background:#07c160;color:#fff}
.meta{font-size:12px;color:#999;margin-bottom:4px}
.msg.self .meta{text-align:right}
.revoked{color:#999;font-style:italic}
.original{font-size:11px;color:#aaa;border-left:3px solid #ddd;padding-left:6px;margin-top:4px}
.system-msg{text-align:center;color:#999;font-size:12px;margin:12px 0}
</style></head><body>`)
	sb.WriteString(`<h1>` + html.EscapeString(convName) + `</h1>`)

	for _, m := range msgs {
		if m.MsgType == "system" {
			sb.WriteString(`<div class="system-msg">` + html.EscapeString(m.Content) + `</div>`)
			continue
		}
		cls := "msg"
		if m.IsFromSelf {
			cls += " self"
		}
		name := m.SenderName
		if m.IsFromSelf {
			name = "我"
		}
		t := m.CreatedAt
		if len(t) > 16 {
			t = t[:16]
		}
		sb.WriteString(`<div class="` + cls + `"><div class="bubble">`)
		sb.WriteString(`<div class="meta">` + html.EscapeString(name) + ` · ` + t + `</div>`)
		if m.IsRevoked {
			sb.WriteString(`<div class="revoked">[消息已撤回]</div>`)
			if m.OriginalContent != "" {
				sb.WriteString(`<div class="original">原内容: ` + html.EscapeString(m.OriginalContent) + `</div>`)
			}
		} else {
			switch m.MsgType {
			case "image":
				sb.WriteString(`[图片]`)
			case "voice":
				sb.WriteString(`[语音]`)
			case "video":
				sb.WriteString(`[视频]`)
			case "file":
				sb.WriteString(`[文件]`)
			default:
				sb.WriteString(html.EscapeString(m.Content))
			}
		}
		sb.WriteString(`</div></div>`)
	}
	sb.WriteString(`</body></html>`)
	return sb.String()
}

func (h *Handler) handleContactSetRemark(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		ContactID string `json:"contact_id"`
		Remark    string `json:"remark"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	_, _ = accDB.Exec(
		`UPDATE contacts SET remark_name = ? WHERE id = ?`,
		params.Remark, params.ContactID,
	)
	if params.Remark != "" {
		_, _ = accDB.Exec(
			`UPDATE conversations SET display_name = ? WHERE id = ? AND type = 'private'`,
			params.Remark, params.ContactID,
		)
	}

	// Real openwechat: sync remark name to WeChat server
	if !h.accountMgr.IsTestMode() {
		if err := h.accountMgr.SetRemarkName(params.AccountID, params.ContactID, params.Remark); err != nil {
			logger.Warn("Failed to set remark via openwechat", "err", err)
		}
	}

	logger.Debug("Contact remark set", "contact", params.ContactID, "remark", params.Remark)
	return NewResponse(req.ID, map[string]interface{}{"ok": true})
}

func (h *Handler) handleSendMedia(req *Request, mediaType string) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		Path           string `json:"path"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" || params.Path == "" {
		return NewErrorResponse(req.ID, -32602, "account_id, conversation_id, and path are required")
	}

	// In real mode, send via WeChat protocol
	if !h.cfg.Testing.Enabled {
		var sendErr error
		switch mediaType {
		case "image":
			sendErr = h.accountMgr.SendImage(params.AccountID, params.ConversationID, params.Path)
		case "file":
			sendErr = h.accountMgr.SendFile(params.AccountID, params.ConversationID, params.Path)
		case "video":
			sendErr = h.accountMgr.SendVideo(params.AccountID, params.ConversationID, params.Path)
		}
		if sendErr != nil {
			return NewErrorResponse(req.ID, -32000, "Send media via WeChat failed: "+sendErr.Error())
		}
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	senderID := "mock_self"
	senderName := "我"
	if !h.cfg.Testing.Enabled {
		if acc, ok := h.accountMgr.GetAccount(params.AccountID); ok {
			senderID = acc.WxID
			senderName = acc.Nickname
		}
	}

	now := time.Now().Format(time.RFC3339)
	result, err := accDB.Exec(
		`INSERT INTO messages (conversation_id, sender_id, sender_name, msg_type, content, is_from_self, send_status, created_at) VALUES (?, ?, ?, ?, ?, 1, 'sent', ?)`,
		params.ConversationID, senderID, senderName, mediaType, params.Path, now,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Insert message failed: "+err.Error())
	}
	msgID, _ := result.LastInsertId()

	preview := "[" + mediaType + "]"
	_, _ = accDB.Exec(
		`UPDATE conversations SET last_message = ?, last_message_at = ?, updated_at = ? WHERE id = ?`,
		preview, now, now, params.ConversationID,
	)

	logger.Debug("Media sent", "account", params.AccountID, "type", mediaType, "path", params.Path)
	return NewResponse(req.ID, map[string]interface{}{"message_id": msgID})
}

// handleContactMembers 获取群聊成员列表
func (h *Handler) handleContactMembers(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and conversation_id are required")
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	// 从 messages 表中提取该会话出现过的发送者作为成员
	rows, err := accDB.Query(
		`SELECT DISTINCT sender_id, sender_name FROM messages
		 WHERE conversation_id = ? AND is_from_self = 0
		 ORDER BY sender_name`,
		params.ConversationID,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Query error: "+err.Error())
	}
	defer rows.Close()

	type member struct {
		ID   string `json:"id"`
		Name string `json:"name"`
	}
	var members []member
	for rows.Next() {
		var m member
		if err := rows.Scan(&m.ID, &m.Name); err != nil {
			continue
		}
		members = append(members, m)
	}
	if members == nil {
		members = []member{}
	}
	return NewResponse(req.ID, map[string]interface{}{"members": members})
}

// ─── 消息重发 ──────────────────────────────────────────────────────────────────

func (h *Handler) handleRetryMessage(req *Request, client *Client) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		MessageID int64  `json:"message_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	var convID, content, msgType string
	err = accDB.QueryRow(
		`SELECT conversation_id, content, msg_type FROM messages WHERE id = ? AND is_from_self = 1`,
		params.MessageID,
	).Scan(&convID, &content, &msgType)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Message not found: "+err.Error())
	}

	// In real mode, actually resend via WeChat
	if !h.cfg.Testing.Enabled {
		var sendErr error
		switch msgType {
		case "text":
			sendErr = h.accountMgr.SendText(params.AccountID, convID, content)
		case "image":
			sendErr = h.accountMgr.SendImage(params.AccountID, convID, content)
		case "file":
			sendErr = h.accountMgr.SendFile(params.AccountID, convID, content)
		case "video":
			sendErr = h.accountMgr.SendVideo(params.AccountID, convID, content)
		}
		if sendErr != nil {
			return NewErrorResponse(req.ID, -32000, "Retry send failed: "+sendErr.Error())
		}
	}

	now := time.Now().Format(time.RFC3339)
	_, _ = accDB.Exec(
		`UPDATE messages SET send_status = 'sent', created_at = ? WHERE id = ?`,
		now, params.MessageID,
	)
	_, _ = accDB.Exec(
		`UPDATE conversations SET last_message = ?, last_message_at = ? WHERE id = ?`,
		content, now, convID,
	)
	logger.Debug("Message retried", "msg_id", params.MessageID)
	return NewResponse(req.ID, map[string]interface{}{"message_id": params.MessageID})
}

// ─── 会话置顶 / 静音 ──────────────────────────────────────────────────────────

func (h *Handler) handleConversationPin(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		Pinned         bool   `json:"pinned"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	pinVal := 0
	if params.Pinned {
		pinVal = 1
	}
	_, _ = accDB.Exec(`UPDATE conversations SET is_pinned = ? WHERE id = ?`, pinVal, params.ConversationID)
	return NewResponse(req.ID, map[string]interface{}{"pinned": params.Pinned})
}

func (h *Handler) handleConversationMute(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		Muted          bool   `json:"muted"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	muteVal := 0
	if params.Muted {
		muteVal = 1
	}
	_, _ = accDB.Exec(`UPDATE conversations SET is_muted = ? WHERE id = ?`, muteVal, params.ConversationID)
	return NewResponse(req.ID, map[string]interface{}{"muted": params.Muted})
}

func (h *Handler) handleConversationDelete(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and conversation_id are required")
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	cid := params.ConversationID
	_, _ = accDB.Exec(`DELETE FROM media WHERE message_id IN (SELECT id FROM messages WHERE conversation_id = ?)`, cid)
	_, _ = accDB.Exec(`DELETE FROM messages WHERE conversation_id = ?`, cid)
	_, _ = accDB.Exec(`DELETE FROM notification_settings WHERE conversation_id = ?`, cid)
	_, _ = accDB.Exec(`DELETE FROM conversations WHERE id = ?`, cid)
	logger.Info("[RPC] conversation.delete", "account", params.AccountID, "conversation", cid)
	return NewResponse(req.ID, map[string]interface{}{"deleted": true, "conversation_id": cid})
}

// ─── 好友请求 ──────────────────────────────────────────────────────────────────

func (h *Handler) handleFriendRequestList(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		Status    string `json:"status"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	query := `SELECT id, from_id, from_name, COALESCE(hello_msg,''), status, created_at FROM friend_requests`
	args := []interface{}{}
	if params.Status != "" {
		query += ` WHERE status = ?`
		args = append(args, params.Status)
	}
	query += ` ORDER BY created_at DESC`

	rows, err := accDB.Query(query, args...)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Query error: "+err.Error())
	}
	defer rows.Close()

	type friendReq struct {
		ID        int64  `json:"id"`
		FromID    string `json:"from_id"`
		FromName  string `json:"from_name"`
		HelloMsg  string `json:"hello_msg"`
		Status    string `json:"status"`
		CreatedAt string `json:"created_at"`
	}
	var list []friendReq
	for rows.Next() {
		var r friendReq
		if err := rows.Scan(&r.ID, &r.FromID, &r.FromName, &r.HelloMsg, &r.Status, &r.CreatedAt); err != nil {
			continue
		}
		list = append(list, r)
	}
	if list == nil {
		list = []friendReq{}
	}
	return NewResponse(req.ID, map[string]interface{}{"requests": list})
}

func (h *Handler) handleFriendRequestAgree(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		RequestID int64  `json:"request_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	var fromID, fromName string
	err = accDB.QueryRow(`SELECT from_id, from_name FROM friend_requests WHERE id = ?`, params.RequestID).
		Scan(&fromID, &fromName)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Request not found")
	}

	// In real mode, call openwechat msg.Agree()
	if !h.cfg.Testing.Enabled {
		if err := h.accountMgr.AgreeFriendRequest(params.AccountID, fromID); err != nil {
			logger.Warn("openwechat Agree() failed (may still work)", "err", err)
		}
	}

	_, _ = accDB.Exec(`UPDATE friend_requests SET status = 'agreed' WHERE id = ?`, params.RequestID)

	now := time.Now().Format(time.RFC3339)
	_, _ = accDB.Exec(
		`INSERT OR IGNORE INTO contacts (id, username, nickname, type, updated_at) VALUES (?, ?, ?, 'friend', ?)`,
		fromID, fromID, fromName, now,
	)
	logger.Info("Friend request agreed", "from", fromID, "name", fromName)
	return NewResponse(req.ID, map[string]interface{}{"agreed": true, "from_id": fromID})
}

func (h *Handler) handleFriendRequestReject(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		RequestID int64  `json:"request_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	_, _ = accDB.Exec(`UPDATE friend_requests SET status = 'rejected' WHERE id = ?`, params.RequestID)
	return NewResponse(req.ID, map[string]interface{}{"rejected": true})
}

// ─── 自动回复 ──────────────────────────────────────────────────────────────────

func (h *Handler) handleAutoReplyList(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	rows, err := accDB.Query(`SELECT id, pattern, reply, match_type, enabled, COALESCE(reply_type, 'text') FROM auto_replies ORDER BY id`)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Query error: "+err.Error())
	}
	defer rows.Close()

	type rule struct {
		ID        int64  `json:"id"`
		Pattern   string `json:"pattern"`
		Reply     string `json:"reply"`
		MatchType string `json:"match_type"`
		ReplyType string `json:"reply_type"`
		Enabled   bool   `json:"enabled"`
	}
	var list []rule
	for rows.Next() {
		var r rule
		var enabled int
		if err := rows.Scan(&r.ID, &r.Pattern, &r.Reply, &r.MatchType, &enabled, &r.ReplyType); err != nil {
			continue
		}
		r.Enabled = enabled == 1
		list = append(list, r)
	}
	if list == nil {
		list = []rule{}
	}
	return NewResponse(req.ID, map[string]interface{}{"rules": list})
}

func (h *Handler) handleAutoReplyAdd(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		Pattern   string `json:"pattern"`
		Reply     string `json:"reply"`
		MatchType string `json:"match_type"`
		ReplyType string `json:"reply_type"` // text, image, file
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.Pattern == "" || params.Reply == "" {
		return NewErrorResponse(req.ID, -32602, "pattern and reply are required")
	}
	if params.MatchType == "" {
		params.MatchType = "keyword"
	}
	if params.ReplyType == "" {
		params.ReplyType = "text"
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	result, err := accDB.Exec(
		`INSERT INTO auto_replies (pattern, reply, match_type, reply_type) VALUES (?, ?, ?, ?)`,
		params.Pattern, params.Reply, params.MatchType, params.ReplyType,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Insert failed: "+err.Error())
	}
	id, _ := result.LastInsertId()
	return NewResponse(req.ID, map[string]interface{}{"id": id})
}

func (h *Handler) handleAutoReplyDelete(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		ID        int64  `json:"id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	_, _ = accDB.Exec(`DELETE FROM auto_replies WHERE id = ?`, params.ID)
	return NewResponse(req.ID, map[string]interface{}{"deleted": true})
}

func (h *Handler) handleAutoReplyToggle(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		ID        int64  `json:"id"`
		Enabled   bool   `json:"enabled"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	val := 0
	if params.Enabled {
		val = 1
	}
	_, _ = accDB.Exec(`UPDATE auto_replies SET enabled = ? WHERE id = ?`, val, params.ID)
	return NewResponse(req.ID, map[string]interface{}{"enabled": params.Enabled})
}

// ─── 会话统计 ──────────────────────────────────────────────────────────────────

func (h *Handler) handleConversationInfo(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and conversation_id are required")
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	type msgTypeStat struct {
		MsgType string
		Count   int
	}

	// 总消息数、自己发的数、最早最晚时间
	var total, fromSelf int
	var firstAt, lastAt string
	_ = accDB.QueryRow(
		`SELECT COUNT(*), SUM(CASE WHEN is_from_self=1 THEN 1 ELSE 0 END),
		        MIN(created_at), MAX(created_at)
		 FROM messages WHERE conversation_id = ?`,
		params.ConversationID,
	).Scan(&total, &fromSelf, &firstAt, &lastAt)

	// 按消息类型统计
	rows, err := accDB.Query(
		`SELECT msg_type, COUNT(*) FROM messages WHERE conversation_id = ? GROUP BY msg_type`,
		params.ConversationID,
	)
	typeCounts := map[string]int{}
	if err == nil {
		defer rows.Close()
		for rows.Next() {
			var t string
			var c int
			if rows.Scan(&t, &c) == nil {
				typeCounts[t] = c
			}
		}
	}

	// 参与人数
	var senderCount int
	_ = accDB.QueryRow(
		`SELECT COUNT(DISTINCT sender_id) FROM messages WHERE conversation_id = ? AND is_from_self = 0`,
		params.ConversationID,
	).Scan(&senderCount)

	return NewResponse(req.ID, map[string]interface{}{
		"total":         total,
		"from_self":     fromSelf,
		"from_others":   total - fromSelf,
		"first_at":      firstAt,
		"last_at":       lastAt,
		"sender_count":  senderCount,
		"type_counts":   typeCounts,
	})
}

// ─── 群成员完整列表 ────────────────────────────────────────────────────────────

func (h *Handler) handleGroupMembersFull(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and conversation_id are required")
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	// 从 contacts 表找类型匹配该群的成员，同时联合 messages 找出现过的发言者
	rows, err := accDB.Query(
		`SELECT DISTINCT m.sender_id, m.sender_name,
		        COALESCE(c.nickname, m.sender_name) as nickname,
		        COALESCE(c.remark_name, '') as remark_name
		 FROM messages m
		 LEFT JOIN contacts c ON c.id = m.sender_id
		 WHERE m.conversation_id = ?
		 ORDER BY nickname`,
		params.ConversationID,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Query error: "+err.Error())
	}
	defer rows.Close()

	type member struct {
		ID         string `json:"id"`
		Name       string `json:"name"`
		Nickname   string `json:"nickname"`
		RemarkName string `json:"remark_name"`
	}
	selfID := "mock_self"
	selfName := "我"
	if !h.cfg.Testing.Enabled {
		if acc, ok := h.accountMgr.GetAccount(params.AccountID); ok {
			selfID = acc.WxID
			selfName = acc.Nickname
		}
	}

	var members []member
	for rows.Next() {
		var m member
		if err := rows.Scan(&m.ID, &m.Name, &m.Nickname, &m.RemarkName); err != nil {
			continue
		}
		if m.ID == selfID {
			m.Nickname = selfName
		}
		members = append(members, m)
	}

	hasSelf := false
	for _, m := range members {
		if m.ID == selfID {
			hasSelf = true
			break
		}
	}
	if !hasSelf {
		members = append([]member{{ID: selfID, Name: selfID, Nickname: selfName, RemarkName: ""}}, members...)
	}

	if members == nil {
		members = []member{}
	}
	return NewResponse(req.ID, map[string]interface{}{
		"members": members,
		"count":   len(members),
	})
}

// ─── 免打扰 ───────────────────────────────────────────────────────────────────

func (h *Handler) handleDndGet(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	var enabled int
	var startTime, endTime string
	_ = accDB.QueryRow(`SELECT enabled, start_time, end_time FROM dnd_settings WHERE id = 1`).Scan(&enabled, &startTime, &endTime)
	return NewResponse(req.ID, map[string]interface{}{
		"enabled":    enabled == 1,
		"start_time": startTime,
		"end_time":   endTime,
	})
}

func (h *Handler) handleDndSet(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		Enabled   *bool  `json:"enabled"`
		StartTime string `json:"start_time"`
		EndTime   string `json:"end_time"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	if params.Enabled != nil {
		val := 0
		if *params.Enabled {
			val = 1
		}
		_, _ = accDB.Exec(`UPDATE dnd_settings SET enabled = ? WHERE id = 1`, val)
	}
	if params.StartTime != "" {
		_, _ = accDB.Exec(`UPDATE dnd_settings SET start_time = ? WHERE id = 1`, params.StartTime)
	}
	if params.EndTime != "" {
		_, _ = accDB.Exec(`UPDATE dnd_settings SET end_time = ? WHERE id = 1`, params.EndTime)
	}
	return NewResponse(req.ID, map[string]interface{}{"ok": true})
}

// ─── 登录配置 ─────────────────────────────────────────────────────────────────

func (h *Handler) handleLoginConfig(req *Request) *Response {
	return NewResponse(req.ID, map[string]interface{}{
		"hot_login_enabled":  h.cfg.Login.HotLoginEnabled,
		"hot_storage":        "database",
		"push_login_enabled": h.cfg.Login.PushLoginEnabled,
		"desktop_mode":       h.cfg.Login.DesktopMode,
		"test_mode":          h.cfg.Testing.Enabled,
		"media_download_dir": h.cfg.Media.DownloadDir,
		"media_auto_download": h.cfg.Media.AutoDownload,
	})
}

func (h *Handler) handleAccountSwitch(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	acc, ok := h.accountMgr.GetAccount(params.AccountID)
	if !ok {
		return NewErrorResponse(req.ID, -32000, "Account not found: "+params.AccountID)
	}
	return NewResponse(req.ID, map[string]interface{}{
		"account_id": acc.ID,
		"nickname":   acc.Nickname,
		"status":     acc.Status,
	})
}

func (h *Handler) handleNotificationGet(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	var notifyMode string
	var soundEnabled, previewEnabled int
	err = accDB.QueryRow(
		`SELECT COALESCE(notify_mode,'default'), COALESCE(sound_enabled,1), COALESCE(preview_enabled,1) FROM notification_settings WHERE conversation_id = ?`,
		params.ConversationID,
	).Scan(&notifyMode, &soundEnabled, &previewEnabled)
	if err != nil {
		notifyMode = "default"
		soundEnabled = 1
		previewEnabled = 1
	}
	return NewResponse(req.ID, map[string]interface{}{
		"notify_mode":     notifyMode,
		"sound_enabled":   soundEnabled == 1,
		"preview_enabled": previewEnabled == 1,
	})
}

func (h *Handler) handleNotificationSet(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		NotifyMode     string `json:"notify_mode"`
		SoundEnabled   *bool  `json:"sound_enabled"`
		PreviewEnabled *bool  `json:"preview_enabled"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and conversation_id are required")
	}
	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}
	mode := "default"
	if params.NotifyMode != "" {
		mode = params.NotifyMode
	}
	sound := 1
	if params.SoundEnabled != nil && !*params.SoundEnabled {
		sound = 0
	}
	preview := 1
	if params.PreviewEnabled != nil && !*params.PreviewEnabled {
		preview = 0
	}
	_, _ = accDB.Exec(
		`INSERT OR REPLACE INTO notification_settings (conversation_id, notify_mode, sound_enabled, preview_enabled) VALUES (?, ?, ?, ?)`,
		params.ConversationID, mode, sound, preview,
	)
	return NewResponse(req.ID, map[string]interface{}{"ok": true})
}

func (h *Handler) handleBatchSend(req *Request) *Response {
	var params struct {
		AccountID      string   `json:"account_id"`
		ConversationIDs []string `json:"conversation_ids"`
		Content        string   `json:"content"`
		MsgType        string   `json:"msg_type"` // text, image, file
		Path           string   `json:"path"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || len(params.ConversationIDs) == 0 {
		return NewErrorResponse(req.ID, -32602, "account_id and conversation_ids are required")
	}
	if params.MsgType == "" {
		params.MsgType = "text"
	}

	var successCount, failCount int
	for _, cid := range params.ConversationIDs {
		if !h.cfg.Testing.Enabled {
			var sendErr error
			switch params.MsgType {
			case "image":
				sendErr = h.accountMgr.SendImage(params.AccountID, cid, params.Path)
			case "file":
				sendErr = h.accountMgr.SendFile(params.AccountID, cid, params.Path)
			default:
				sendErr = h.accountMgr.SendText(params.AccountID, cid, params.Content)
			}
			if sendErr != nil {
				failCount++
				logger.Warn("Batch send failed", "conversation", cid, "err", sendErr)
				continue
			}
		}
		{
			successCount++
			accDB, dbErr := h.db.AccountDB(params.AccountID)
			if dbErr == nil {
				now := time.Now().Format(time.RFC3339)
				senderID := "self"
				senderName := "我"
				if acc, ok := h.accountMgr.GetAccount(params.AccountID); ok {
					senderID = acc.WxID
					senderName = acc.Nickname
				}
				content := params.Content
				msgType := params.MsgType
				if msgType == "image" {
					content = "[图片]"
				} else if msgType == "file" {
					content = "[文件]"
				}
				_, _ = accDB.Exec(
					`INSERT INTO messages (conversation_id, sender_id, sender_name, msg_type, content, is_from_self, send_status, created_at) VALUES (?, ?, ?, ?, ?, 1, 'sent', ?)`,
					cid, senderID, senderName, msgType, content, now,
				)
				_, _ = accDB.Exec(
					`UPDATE conversations SET last_message = ?, last_message_at = ?, updated_at = ? WHERE id = ?`,
					content, now, now, cid,
				)
			}
		}
	}
	return NewResponse(req.ID, map[string]interface{}{
		"success_count": successCount,
		"fail_count":    failCount,
	})
}

func (h *Handler) handleGroupInvite(req *Request) *Response {
	var params struct {
		AccountID string   `json:"account_id"`
		GroupID   string   `json:"group_id"`
		FriendIDs []string `json:"friend_ids"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.GroupID == "" || len(params.FriendIDs) == 0 {
		return NewErrorResponse(req.ID, -32602, "account_id, group_id, and friend_ids are required")
	}
	if err := h.accountMgr.InviteToGroup(params.AccountID, params.GroupID, params.FriendIDs); err != nil {
		return NewErrorResponse(req.ID, -32000, "Invite failed: "+err.Error())
	}
	return NewResponse(req.ID, map[string]interface{}{"ok": true})
}

func (h *Handler) handleSendEmoticon(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		MD5            string `json:"md5"`
		Path           string `json:"path"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ConversationID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and conversation_id required")
	}
	if params.MD5 == "" && params.Path == "" {
		return NewErrorResponse(req.ID, -32602, "md5 or path required")
	}
	if err := h.accountMgr.SendEmoticon(params.AccountID, params.ConversationID, params.MD5, params.Path); err != nil {
		return NewErrorResponse(req.ID, -32000, "Send emoticon failed: "+err.Error())
	}
	return NewResponse(req.ID, map[string]interface{}{"ok": true})
}

func (h *Handler) handleSaveAvatar(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		ContactID string `json:"contact_id"`
		SavePath  string `json:"save_path"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ContactID == "" || params.SavePath == "" {
		return NewErrorResponse(req.ID, -32602, "account_id, contact_id, save_path required")
	}
	if err := h.accountMgr.SaveAvatar(params.AccountID, params.ContactID, params.SavePath); err != nil {
		return NewErrorResponse(req.ID, -32000, "Save avatar failed: "+err.Error())
	}
	// Update avatar_url in DB
	accDB, err := h.db.AccountDB(params.AccountID)
	if err == nil {
		_, _ = accDB.Exec(`UPDATE contacts SET avatar_url = ? WHERE id = ?`, params.SavePath, params.ContactID)
	}
	return NewResponse(req.ID, map[string]interface{}{"path": params.SavePath})
}

func (h *Handler) handleGroupCreate(req *Request) *Response {
	var params struct {
		AccountID       string   `json:"account_id"`
		Topic           string   `json:"topic"`
		FriendUsernames []string `json:"friend_usernames"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || len(params.FriendUsernames) < 2 {
		return NewErrorResponse(req.ID, -32602, "account_id and at least 2 friend_usernames required")
	}
	groupUsername, err := h.accountMgr.CreateGroup(params.AccountID, params.Topic, params.FriendUsernames)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Create group failed: "+err.Error())
	}
	return NewResponse(req.ID, map[string]interface{}{"group_username": groupUsername})
}

func (h *Handler) handleContactPin(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
		ContactID string `json:"contact_id"`
		Pin       bool   `json:"pin"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.ContactID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and contact_id required")
	}
	if !h.accountMgr.IsTestMode() {
		if err := h.accountMgr.PinContact(params.AccountID, params.ContactID, params.Pin); err != nil {
			logger.Warn("Failed to pin contact via openwechat", "err", err)
		}
	}
	// Also update local DB
	accDB, err := h.db.AccountDB(params.AccountID)
	if err == nil {
		pinVal := 0
		if params.Pin {
			pinVal = 1
		}
		_, _ = accDB.Exec(`UPDATE conversations SET is_pinned = ? WHERE id = ?`, pinVal, params.ContactID)
	}
	return NewResponse(req.ID, map[string]interface{}{"ok": true})
}

func (h *Handler) handleEmojiList(req *Request) *Response {
	names := wechat.ListEmojiNames()
	emojis := make([]map[string]string, 0, len(names))
	for _, n := range names {
		emojis = append(emojis, map[string]string{
			"name": n,
			"text": wechat.GetEmojiText(n),
		})
	}
	return NewResponse(req.ID, map[string]interface{}{"emojis": emojis})
}

func (h *Handler) handleSessionDump(req *Request) *Response {
	var params struct {
		AccountID string `json:"account_id"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" {
		return NewErrorResponse(req.ID, -32602, "account_id required")
	}
	if err := h.accountMgr.DumpHotReloadStorage(params.AccountID); err != nil {
		return NewErrorResponse(req.ID, -32000, "Dump session failed: "+err.Error())
	}
	return NewResponse(req.ID, map[string]interface{}{"ok": true})
}
