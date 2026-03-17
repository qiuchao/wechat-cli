package testmode

import (
	"database/sql"
	"fmt"
	"math/rand"
	"regexp"
	"strings"
	"time"

	"github.com/qiuchao/wechat-cli/daemon/logger"
)

var randomMessages = []string{
	"你好啊", "在干嘛呢？", "吃饭了没", "明天有空吗？", "好的收到",
	"哈哈哈", "今天天气不错", "周末去哪玩？", "加油💪", "晚安🌙",
	"早上好☀️", "发个红包呗", "收到", "OK没问题", "我知道了",
	"稍等一下", "马上到", "已经发了", "看到了", "确认一下",
}

var tickleMessages = []string{
	`%s 拍了拍 你`,
	`%s 拍了拍 你 的脑袋`,
	`%s 轻轻拍了拍 你`,
}

var systemMessages = []string{
	`%s 加入了群聊`,
	`你们已经是好友了，可以开始聊天了`,
	`%s 修改了群名称`,
}

type MessageSimulator struct {
	interval  time.Duration
	testData  *TestData
	accountID string
	db        *sql.DB
	broadcast func(method string, params interface{})
	stopCh    chan struct{}
}

func NewMessageSimulator(db *sql.DB, accountID string, testData *TestData, interval time.Duration, broadcast func(string, interface{})) *MessageSimulator {
	return &MessageSimulator{
		interval:  interval,
		testData:  testData,
		accountID: accountID,
		db:        db,
		broadcast: broadcast,
		stopCh:    make(chan struct{}),
	}
}

func (s *MessageSimulator) Start() {
	go s.run()
}

func (s *MessageSimulator) Stop() {
	close(s.stopCh)
}

func (s *MessageSimulator) run() {
	rng := rand.New(rand.NewSource(time.Now().UnixNano()))
	ticker := time.NewTicker(s.interval)
	defer ticker.Stop()
	count := 0

	for {
		select {
		case <-s.stopCh:
			logger.Info("Message simulator stopped", "account", s.accountID)
			return
		case <-ticker.C:
			count++
			// 每 10 条触发一次好友请求
			if count%10 == 0 {
				s.sendFriendRequest(rng)
			} else if count%5 == 0 {
				s.sendSpecialMessage(rng)
			} else {
				s.sendRandomMessage(rng)
			}
		}
	}
}

func (s *MessageSimulator) sendFriendRequest(rng *rand.Rand) {
	// 模拟一个陌生人发来加好友请求
	strangers := []struct{ id, name, msg string }{
		{"stranger_001", "陌生人小A", "你好，我是通过群聊认识你的"},
		{"stranger_002", "新朋友B", "Hi，我们有共同好友"},
		{"stranger_003", "路人甲", "加个好友吧"},
		{"stranger_004", "同城用户", "附近的人，交个朋友"},
	}
	s2 := strangers[rng.Intn(len(strangers))]
	now := time.Now().Format(time.RFC3339)

	result, err := s.db.Exec(
		`INSERT INTO friend_requests (from_id, from_name, hello_msg, status, created_at) VALUES (?, ?, ?, 'pending', ?)`,
		s2.id, s2.name, s2.msg, now,
	)
	if err != nil {
		return
	}
	reqID, _ := result.LastInsertId()

	if s.broadcast != nil {
		s.broadcast("event.friend_request", map[string]interface{}{
			"account_id": s.accountID,
			"request": map[string]interface{}{
				"id":        reqID,
				"from_id":   s2.id,
				"from_name": s2.name,
				"hello_msg": s2.msg,
				"status":    "pending",
			},
		})
	}
	logger.Debug("Simulator: friend request from", "name", s2.name)
}

func (s *MessageSimulator) sendSpecialMessage(rng *rand.Rand) {
	if len(s.testData.Users) == 0 {
		return
	}
	user := s.testData.Users[rng.Intn(len(s.testData.Users))]
	conversationID := user.ID

	// 30% 概率发系统消息（群内），70% 拍一拍
	var msgType, content string
	if rng.Intn(10) < 3 && len(s.testData.Groups) > 0 {
		group := s.testData.Groups[rng.Intn(len(s.testData.Groups))]
		conversationID = group.ID
		tmpl := systemMessages[rng.Intn(len(systemMessages))]
		content = fmt.Sprintf(tmpl, user.Nickname)
		msgType = "system"
	} else {
		tmpl := tickleMessages[rng.Intn(len(tickleMessages))]
		content = fmt.Sprintf(tmpl, user.Nickname)
		msgType = "tickle"
	}

	now := time.Now().Format(time.RFC3339)
	result, err := s.db.Exec(
		`INSERT INTO messages (conversation_id, sender_id, sender_name, msg_type, content, is_from_self, created_at)
		 VALUES (?, ?, ?, ?, ?, 0, ?)`,
		conversationID, user.ID, user.Nickname, msgType, content, now,
	)
	if err != nil {
		return
	}
	msgID, _ := result.LastInsertId()

	_, _ = s.db.Exec(
		`UPDATE conversations SET last_message = ?, last_message_at = ?, unread_count = unread_count + 1, updated_at = ? WHERE id = ?`,
		content, now, now, conversationID,
	)

	if s.broadcast != nil {
		s.broadcast("event.new_message", map[string]interface{}{
			"account_id": s.accountID,
			"message": map[string]interface{}{
				"id":              msgID,
				"conversation_id": conversationID,
				"sender_id":       user.ID,
				"sender_name":     user.Nickname,
				"msg_type":        msgType,
				"content":         content,
				"is_from_self":    false,
				"created_at":      now,
			},
		})
		var displayName string
		row := s.db.QueryRow(`SELECT display_name FROM conversations WHERE id = ?`, conversationID)
		_ = row.Scan(&displayName)
		var unreadCount int
		row = s.db.QueryRow(`SELECT unread_count FROM conversations WHERE id = ?`, conversationID)
		_ = row.Scan(&unreadCount)
		s.broadcast("event.conversation_updated", map[string]interface{}{
			"account_id": s.accountID,
			"conversation": map[string]interface{}{
				"id": conversationID, "display_name": displayName,
				"last_message": content, "last_message_at": now, "unread_count": unreadCount,
			},
		})
	}
}

// checkAndAutoReply 检查是否有匹配的自动回复规则，若有则延迟 1-3 秒后发送回复
func (s *MessageSimulator) checkAndAutoReply(conversationID, incomingContent string) {
	rows, err := s.db.Query(
		`SELECT pattern, reply, match_type, COALESCE(reply_type, 'text') FROM auto_replies WHERE enabled = 1`,
	)
	if err != nil {
		return
	}
	defer rows.Close()

	type rule struct {
		pattern, reply, matchType, replyType string
	}
	var matched *rule
	lower := strings.ToLower(incomingContent)
	for rows.Next() {
		var r rule
		if err := rows.Scan(&r.pattern, &r.reply, &r.matchType, &r.replyType); err != nil {
			continue
		}
		p := strings.ToLower(r.pattern)
		hit := false
		switch r.matchType {
		case "prefix":
			hit = strings.HasPrefix(lower, p)
		case "exact":
			hit = lower == p
		case "regex":
			if re, err := regexp.Compile(r.pattern); err == nil {
				hit = re.MatchString(incomingContent)
			}
		default: // keyword
			hit = strings.Contains(lower, p)
		}
		if hit {
			cp := r
			matched = &cp
			break
		}
	}
	if matched == nil {
		return
	}

	replyContent := matched.reply
	replyType := matched.replyType
	if replyType == "" {
		replyType = "text"
	}
	go func() {
		time.Sleep(time.Duration(1+rand.Intn(3)) * time.Second)
		now := time.Now().Format(time.RFC3339)

		displayContent := replyContent
		switch replyType {
		case "image":
			displayContent = "[图片]"
		case "file":
			displayContent = "[文件]"
		}

		result, err := s.db.Exec(
			`INSERT INTO messages (conversation_id, sender_id, sender_name, msg_type, content, is_from_self, send_status, created_at)
			 VALUES (?, 'mock_self', '我', ?, ?, 1, 'sent', ?)`,
			conversationID, replyType, replyContent, now,
		)
		if err != nil {
			return
		}
		msgID, _ := result.LastInsertId()
		_, _ = s.db.Exec(
			`UPDATE conversations SET last_message = ?, last_message_at = ?, updated_at = ? WHERE id = ?`,
			displayContent, now, now, conversationID,
		)
		logger.Debug("Auto-reply sent", "conversation", conversationID, "type", replyType, "reply", replyContent)

		if s.broadcast != nil {
			s.broadcast("event.new_message", map[string]interface{}{
				"account_id": s.accountID,
				"message": map[string]interface{}{
					"id":              msgID,
					"conversation_id": conversationID,
					"sender_id":       "mock_self",
					"sender_name":     "我",
					"msg_type":        replyType,
					"content":         replyContent,
					"is_from_self":    true,
					"created_at":      now,
				},
			})
		}
	}()
}

func (s *MessageSimulator) sendRandomMessage(rng *rand.Rand) {
	if len(s.testData.Users) == 0 {
		return
	}

	user := s.testData.Users[rng.Intn(len(s.testData.Users))]
	content := randomMessages[rng.Intn(len(randomMessages))]

	isGroup := rng.Intn(3) == 0
	var conversationID string
	var senderName string

	isAt := false
	if isGroup && len(s.testData.Groups) > 0 {
		group := s.testData.Groups[rng.Intn(len(s.testData.Groups))]
		conversationID = group.ID
		senderName = user.Nickname
		// 20% chance of @me in group messages
		if rng.Intn(5) == 0 {
			isAt = true
			content = "@我 " + content
		}
	} else {
		conversationID = user.ID
		senderName = user.Nickname
	}

	var extraData string
	if isAt {
		extraData = `{"is_at":"true"}`
	}

	now := time.Now().Format(time.RFC3339)

	result, err := s.db.Exec(
		`INSERT INTO messages (conversation_id, sender_id, sender_name, msg_type, content, extra_data, is_from_self, created_at)
		 VALUES (?, ?, ?, 'text', ?, ?, 0, ?)`,
		conversationID, user.ID, senderName, content, extraData, now,
	)
	if err != nil {
		logger.Error("Simulator: failed to insert message", "err", err)
		return
	}

	msgID, _ := result.LastInsertId()

	_, err = s.db.Exec(
		`UPDATE conversations SET last_message = ?, last_message_at = ?, unread_count = unread_count + 1, updated_at = ? WHERE id = ?`,
		content, now, now, conversationID,
	)
	if err != nil {
		logger.Error("Simulator: failed to update conversation", "err", err)
		return
	}

	logger.Debug("Simulator: sent message", "from", user.ID, "conversation", conversationID, "content", content)

	if s.broadcast != nil {
		s.broadcast("event.new_message", map[string]interface{}{
			"account_id": s.accountID,
			"message": map[string]interface{}{
				"id":              msgID,
				"conversation_id": conversationID,
				"sender_id":       user.ID,
				"sender_name":     senderName,
				"msg_type":        "text",
				"content":         content,
				"extra_data":      extraData,
				"is_from_self":    false,
				"is_at":           isAt,
				"created_at":      now,
			},
		})

		var displayName string
		row := s.db.QueryRow(`SELECT display_name FROM conversations WHERE id = ?`, conversationID)
		if err := row.Scan(&displayName); err != nil {
			displayName = conversationID
		}
		var unreadCount int
		row = s.db.QueryRow(`SELECT unread_count FROM conversations WHERE id = ?`, conversationID)
		_ = row.Scan(&unreadCount)

		s.broadcast("event.conversation_updated", map[string]interface{}{
			"account_id": s.accountID,
			"conversation": map[string]interface{}{
				"id":              conversationID,
				"display_name":    displayName,
				"last_message":    content,
				"last_message_at": now,
				"unread_count":    unreadCount,
			},
		})
	}

	// 检查自动回复（仅私聊）
	if !isGroup {
		s.checkAndAutoReply(conversationID, content)
	}
}
