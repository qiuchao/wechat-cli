package api

import (
	"encoding/json"
	"fmt"
	"html"
	"strings"
	"time"

	"github.com/qiuchao/wechat-cli/daemon/account"
	"github.com/qiuchao/wechat-cli/daemon/config"
	"github.com/qiuchao/wechat-cli/daemon/logger"
	"github.com/qiuchao/wechat-cli/daemon/storage"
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
	case "contact.members":
		return h.handleContactMembers(req)
	case "message.send_image":
		return h.handleSendMedia(req, "image")
	case "message.send_file":
		return h.handleSendMedia(req, "file")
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

	accountID, qrcodeURL, err := h.accountMgr.Login(params.Name)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Login failed: "+err.Error())
	}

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

	if err := h.accountMgr.Logout(params.AccountID); err != nil {
		return NewErrorResponse(req.ID, -32000, "Logout failed: "+err.Error())
	}

	return NewResponse(req.ID, map[string]interface{}{})
}

func (h *Handler) handleAccountList(req *Request) *Response {
	accounts := h.accountMgr.ListAccounts()
	if accounts == nil {
		accounts = []account.AccountInfo{}
	}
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

	rows, err := accDB.Query(
		`SELECT id, display_name, type, COALESCE(last_message, ''), COALESCE(last_message_at, ''), unread_count, is_pinned, COALESCE(draft, ''), COALESCE(updated_at, '')
		 FROM conversations ORDER BY is_pinned DESC, last_message_at DESC`,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Query error: "+err.Error())
	}
	defer rows.Close()

	var conversations []map[string]interface{}
	for rows.Next() {
		var id, displayName, convType, lastMsg, lastMsgAt, draft, updatedAt string
		var unreadCount, isPinned int
		if err := rows.Scan(&id, &displayName, &convType, &lastMsg, &lastMsgAt, &unreadCount, &isPinned, &draft, &updatedAt); err != nil {
			logger.Error("Failed to scan conversation", "err", err)
			continue
		}
		conversations = append(conversations, map[string]interface{}{
			"id":              id,
			"display_name":    displayName,
			"type":            convType,
			"last_message":    lastMsg,
			"last_message_at": lastMsgAt,
			"unread_count":    unreadCount,
			"is_pinned":       isPinned == 1,
			"draft":           draft,
			"updated_at":      updatedAt,
		})
	}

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

	var query string
	var args []interface{}

	if params.BeforeID > 0 {
		query = `SELECT id, conversation_id, sender_id, sender_name, msg_type, COALESCE(content, ''), COALESCE(media_url, ''), COALESCE(media_local_path, ''), COALESCE(reply_to_id, 0), is_from_self, is_revoked, COALESCE(original_content, ''), COALESCE(extra_data, ''), send_status, created_at
				 FROM messages WHERE conversation_id = ? AND id < ? ORDER BY id DESC LIMIT ?`
		args = []interface{}{params.ConversationID, params.BeforeID, params.Limit}
	} else {
		query = `SELECT id, conversation_id, sender_id, sender_name, msg_type, COALESCE(content, ''), COALESCE(media_url, ''), COALESCE(media_local_path, ''), COALESCE(reply_to_id, 0), is_from_self, is_revoked, COALESCE(original_content, ''), COALESCE(extra_data, ''), send_status, created_at
				 FROM messages WHERE conversation_id = ? ORDER BY id DESC LIMIT ?`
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
		messages = append(messages, map[string]interface{}{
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
		})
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

	result, err := accDB.Exec(
		`INSERT INTO messages (conversation_id, sender_id, sender_name, msg_type, content, is_from_self, send_status, created_at) VALUES (?, 'mock_self', '我', 'text', ?, 1, 'sent', ?)`,
		params.ConversationID, params.Content, now,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Insert message failed: "+err.Error())
	}

	msgID, _ := result.LastInsertId()

	_, _ = accDB.Exec(
		`UPDATE conversations SET last_message = ?, last_message_at = ?, updated_at = ? WHERE id = ?`,
		params.Content, now, now, params.ConversationID,
	)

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

	result, err := accDB.Exec(
		`UPDATE messages SET is_revoked = 1, original_content = content, content = '' WHERE id = ? AND is_from_self = 1`,
		params.MessageID,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Revoke failed: "+err.Error())
	}

	rows, _ := result.RowsAffected()
	if rows == 0 {
		return NewErrorResponse(req.ID, -32000, "Message not found or not yours")
	}

	logger.Debug("Message revoked", "account", params.AccountID, "msg_id", params.MessageID)
	return NewResponse(req.ID, map[string]interface{}{})
}

func (h *Handler) handleMessageSearch(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		Query          string `json:"query"`
		Limit          int    `json:"limit"`
	}
	if err := json.Unmarshal(req.Params, &params); err != nil {
		return NewErrorResponse(req.ID, -32602, "Invalid params: "+err.Error())
	}
	if params.AccountID == "" || params.Query == "" {
		return NewErrorResponse(req.ID, -32602, "account_id and query are required")
	}
	if params.Limit <= 0 || params.Limit > 200 {
		params.Limit = 50
	}

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	var rows interface{ Next() bool; Scan(...interface{}) error; Close() error }
	var queryErr error

	if params.ConversationID != "" {
		r, e := accDB.Query(
			`SELECT m.id, m.conversation_id, m.sender_id, m.sender_name, m.msg_type,
			        COALESCE(m.content,''), m.is_from_self, m.is_revoked, m.created_at
			 FROM messages_fts f
			 JOIN messages m ON m.id = f.rowid
			 WHERE f.content MATCH ? AND m.conversation_id = ?
			 ORDER BY m.id DESC LIMIT ?`,
			params.Query, params.ConversationID, params.Limit,
		)
		rows, queryErr = r, e
	} else {
		r, e := accDB.Query(
			`SELECT m.id, m.conversation_id, m.sender_id, m.sender_name, m.msg_type,
			        COALESCE(m.content,''), m.is_from_self, m.is_revoked, m.created_at
			 FROM messages_fts f
			 JOIN messages m ON m.id = f.rowid
			 WHERE f.content MATCH ?
			 ORDER BY m.id DESC LIMIT ?`,
			params.Query, params.Limit,
		)
		rows, queryErr = r, e
	}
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

	rows, err := accDB.Query(
		`SELECT id, COALESCE(username, ''), COALESCE(nickname, ''), COALESCE(remark_name, ''), COALESCE(avatar_url, ''), COALESCE(type, ''), COALESCE(signature, ''), COALESCE(updated_at, '')
		 FROM contacts ORDER BY nickname`,
	)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Query error: "+err.Error())
	}
	defer rows.Close()

	var contacts []map[string]interface{}
	for rows.Next() {
		var id, username, nickname, remarkName, avatarURL, contactType, signature, updatedAt string
		if err := rows.Scan(&id, &username, &nickname, &remarkName, &avatarURL, &contactType, &signature, &updatedAt); err != nil {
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
			"updated_at":  updatedAt,
		})
	}

	if contacts == nil {
		contacts = []map[string]interface{}{}
	}

	return NewResponse(req.ID, map[string]interface{}{
		"contacts": contacts,
	})
}

func (h *Handler) handleMessageExport(req *Request) *Response {
	var params struct {
		AccountID      string `json:"account_id"`
		ConversationID string `json:"conversation_id"`
		Format         string `json:"format"` // "json" | "html"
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

	// 获取所有消息（不限制条数）
	rows, err := accDB.Query(
		`SELECT id, sender_id, sender_name, msg_type, COALESCE(content,''), is_from_self, is_revoked, COALESCE(original_content,''), created_at
		 FROM messages WHERE conversation_id = ? ORDER BY id ASC`,
		params.ConversationID,
	)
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

// handleSendMedia 处理图片/文件发送（测试模式：路径存入 content 字段）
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

	accDB, err := h.db.AccountDB(params.AccountID)
	if err != nil {
		return NewErrorResponse(req.ID, -32000, "Database error: "+err.Error())
	}

	now := time.Now().Format(time.RFC3339)
	result, err := accDB.Exec(
		`INSERT INTO messages (conversation_id, sender_id, sender_name, msg_type, content, is_from_self, send_status, created_at) VALUES (?, 'mock_self', '我', ?, ?, 1, 'sent', ?)`,
		params.ConversationID, mediaType, params.Path, now,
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
