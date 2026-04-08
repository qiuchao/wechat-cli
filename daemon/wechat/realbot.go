package wechat

import (
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"sync"

	"github.com/eatmoreapple/openwechat"
	"github.com/qiuchao/wechat-cli/daemon/config"
	"github.com/qiuchao/wechat-cli/daemon/logger"
	"github.com/qiuchao/wechat-cli/daemon/types"
)

type RealBot struct {
	bot     *openwechat.Bot
	self    *openwechat.Self
	cfg     *config.Config
	mu      sync.RWMutex
	alive   bool
	storage openwechat.HotReloadStorage

	pendingFriendRequests map[string]*openwechat.Message
	sentMessages          map[int64]*openwechat.SentMessage
	sentMsgMu             sync.Mutex

	OnQrCode    func(qrcodeURL string)
	OnScanned   func()
	OnConfirmed func()
	OnLogin     func(user types.UserInfo)
	OnLogout    func()
	OnMessage   func(msg *WeChatMessage)
	OnFriendAdd func(msg *openwechat.Message)
}

type WeChatMessage struct {
	MsgID          string
	Content        string
	FromUserName   string
	ToUserName     string
	SenderNickname string
	SenderID       string
	IsGroup        bool
	IsOfficial     bool // 公众号消息
	GroupID        string
	GroupName      string
	IsSelf         bool
	IsAt           bool
	MsgType        MsgType
	RawMsg         *openwechat.Message
	ExtraData      map[string]string
}

type MsgType string

const (
	MsgTypeText     MsgType = "text"
	MsgTypeImage    MsgType = "image"
	MsgTypeVoice    MsgType = "voice"
	MsgTypeVideo    MsgType = "video"
	MsgTypeFile     MsgType = "file"
	MsgTypeTickle   MsgType = "tickle"
	MsgTypeSystem   MsgType = "system"
	MsgTypeLocation MsgType = "location"
	MsgTypeCard     MsgType = "card"
	MsgTypeRedPacket MsgType = "redpacket"
	MsgTypeTransfer MsgType = "transfer"
	MsgTypeEmoticon     MsgType = "emoticon"
	MsgTypeRecalled     MsgType = "recalled"
	MsgTypeArticle      MsgType = "article"
	MsgTypeVoipInvite   MsgType = "voip"
	MsgTypeGroupRename  MsgType = "group_rename"
	MsgTypeFriendAdd    MsgType = "friend_add"
)

func NewRealBot(cfg *config.Config) *RealBot {
	return &RealBot{
		cfg:                   cfg,
		pendingFriendRequests: make(map[string]*openwechat.Message),
		sentMessages:          make(map[int64]*openwechat.SentMessage),
	}
}

func (b *RealBot) SetStorage(s openwechat.HotReloadStorage) {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.storage = s
}

func (b *RealBot) createBot() *openwechat.Bot {
	var bot *openwechat.Bot
	if b.cfg.Login.DesktopMode {
		bot = openwechat.DefaultBot(openwechat.Desktop)
	} else {
		bot = openwechat.DefaultBot()
	}
	// Inject UTF-8 sanitizing transport to fix XML parse errors in Web mode.
	// Web mode login responses may contain invalid UTF-8 bytes that cause
	// Go's xml.Decoder to fail.
	if httpClient := bot.Caller.Client.HTTPClient(); httpClient != nil {
		transport := httpClient.Transport
		if transport == nil {
			transport = http.DefaultTransport
		}
		httpClient.Transport = &utf8SanitizingTransport{wrapped: transport}
		logger.Debug("[createBot] UTF-8 sanitizing transport injected")
	}
	return bot
}

// LoginAutoOnly attempts Push/Hot login only, never falls back to QR scan.
// Used for background auto-reconnection.
func (b *RealBot) LoginAutoOnly() error {
	logger.Info("[LoginAutoOnly] starting auto-only login", "hasStorage", b.storage != nil)

	b.mu.Lock()
	bot := b.createBot()
	b.bot = bot
	b.mu.Unlock()

	bot.MessageHandler = b.handleMessage

	if b.storage == nil {
		logger.Warn("[LoginAutoOnly] no hot reload storage available")
		return fmt.Errorf("no hot reload storage, cannot auto-login")
	}

	storageHasData := false
	if dbStorage, ok := b.storage.(*DBHotReloadStorage); ok && dbStorage != nil {
		storageHasData = dbStorage.HasData()
	}
	if !storageHasData {
		logger.Warn("[LoginAutoOnly] storage has no data, cannot auto-login")
		return fmt.Errorf("no stored session data, cannot auto-login")
	}
	logger.Info("[LoginAutoOnly] storage has data, proceeding")

	var loginErr error
	if b.cfg.Login.PushLoginEnabled {
		logger.Info("[LoginAutoOnly] attempting push login...")
		loginErr = bot.PushLogin(b.storage, openwechat.DoNothingBotLoginOption)
		if loginErr != nil {
			logger.Warn("[LoginAutoOnly] push login failed", "err", loginErr)
		} else {
			logger.Info("[LoginAutoOnly] push login succeeded")
		}
	}
	if loginErr != nil && b.cfg.Login.HotLoginEnabled {
		logger.Info("[LoginAutoOnly] attempting hot login...")
		loginErr = bot.HotLogin(b.storage, openwechat.DoNothingBotLoginOption)
		if loginErr != nil {
			logger.Warn("[LoginAutoOnly] hot login failed", "err", loginErr)
		} else {
			logger.Info("[LoginAutoOnly] hot login succeeded")
		}
	}
	if loginErr != nil {
		logger.Error("[LoginAutoOnly] all auto login methods failed", "err", loginErr)
		return fmt.Errorf("auto re-login failed: %w", loginErr)
	}

	logger.Info("[LoginAutoOnly] login successful, getting current user...")
	self, err := bot.GetCurrentUser()
	if err != nil {
		logger.Error("[LoginAutoOnly] failed to get current user after login", "err", err)
		return fmt.Errorf("get current user: %w", err)
	}

	b.mu.Lock()
	b.self = self
	b.alive = true
	b.mu.Unlock()

	userInfo := types.UserInfo{
		ID:       self.UserName,
		Nickname: self.NickName,
		WxID:     self.UserName,
	}

	logger.Info("[LoginAutoOnly] completed", "nickname", self.NickName, "username", self.UserName)
	if b.OnLogin != nil {
		b.OnLogin(userInfo)
	}

	go func() {
		defer func() {
			if r := recover(); r != nil {
				logger.Error("[LoginAutoOnly] Block goroutine panic", "panic", r)
			}
		}()
		logger.Info("[LoginAutoOnly] bot.Block() started, waiting for session end")
		bot.Block()
		b.mu.Lock()
		b.alive = false
		b.mu.Unlock()
		logger.Info("[LoginAutoOnly] bot session ended (Block returned)")
		if b.OnLogout != nil {
			b.OnLogout()
		}
	}()

	return nil
}

func (b *RealBot) Login() error {
	logger.Info("[Login] starting login flow", "hasStorage", b.storage != nil,
		"pushEnabled", b.cfg.Login.PushLoginEnabled, "hotEnabled", b.cfg.Login.HotLoginEnabled,
		"desktopMode", b.cfg.Login.DesktopMode)

	b.mu.Lock()
	bot := b.createBot()
	b.bot = bot
	b.mu.Unlock()

	bot.MessageHandler = b.handleMessage

	loggedIn := false

	storageHasData := false
	if dbStorage, ok := b.storage.(*DBHotReloadStorage); ok && dbStorage != nil {
		storageHasData = dbStorage.HasData()
		logger.Info("[Login] checked storage data", "hasData", storageHasData)
	}

	if storageHasData && b.cfg.Login.PushLoginEnabled {
		logger.Info("[Login] step 1: attempting push login (no QR)...")
		// Use DoNothingBotLoginOption to prevent internal fallback to ScanLogin
		// which would use PrintlnQrcodeUrl instead of our TUI callback.
		if err := bot.PushLogin(b.storage, openwechat.DoNothingBotLoginOption); err == nil {
			logger.Info("[Login] push login succeeded")
			loggedIn = true
		} else {
			logger.Warn("[Login] push login failed", "err", err)
		}
	} else {
		logger.Info("[Login] step 1: push login skipped", "storageHasData", storageHasData, "pushEnabled", b.cfg.Login.PushLoginEnabled)
	}

	if !loggedIn && storageHasData && b.cfg.Login.HotLoginEnabled {
		logger.Info("[Login] step 2: attempting hot login...")
		if err := bot.HotLogin(b.storage, openwechat.DoNothingBotLoginOption); err == nil {
			logger.Info("[Login] hot login succeeded")
			loggedIn = true
		} else {
			logger.Warn("[Login] hot login failed", "err", err)
		}
	} else if !loggedIn {
		logger.Info("[Login] step 2: hot login skipped", "storageHasData", storageHasData, "hotEnabled", b.cfg.Login.HotLoginEnabled)
	}

	if !loggedIn {
		logger.Info("[Login] step 3: falling back to QR code login, creating new bot instance")
		bot = b.createBot()
		b.mu.Lock()
		b.bot = bot
		b.mu.Unlock()

		bot.UUIDCallback = func(uuid string) {
			loginURL := "https://login.weixin.qq.com/l/" + uuid
			logger.Info("[Login] QR code URL generated", "url", loginURL)
			if b.OnQrCode != nil {
				logger.Info("[Login] broadcasting QR code to TUI via OnQrCode callback")
				b.OnQrCode(loginURL)
			}
		}
		bot.ScanCallBack = func(_ openwechat.CheckLoginResponse) {
			logger.Info("[Login] QR code scanned by user, waiting for phone confirmation")
			if b.OnScanned != nil {
				b.OnScanned()
			}
		}
		bot.LoginCallBack = func(_ openwechat.CheckLoginResponse) {
			logger.Info("[Login] user confirmed login on phone")
			if b.OnConfirmed != nil {
				b.OnConfirmed()
			}
		}
		bot.MessageHandler = b.handleMessage

		logger.Info("[Login] calling bot.Login(), waiting for QR scan...")
		if err := bot.Login(); err != nil {
			logger.Error("[Login] QR code login failed", "err", err)
			return fmt.Errorf("wechat login: %w", err)
		}
		logger.Info("[Login] QR code login completed successfully")
		// 扫码登录后手动保存 session，因为新 bot 实例没有绑定 hotReloadStorage
		if b.storage != nil {
			if err := bot.DumpTo(b.storage); err != nil {
				logger.Warn("[Login] failed to dump session after QR login", "err", err)
			} else {
				logger.Info("[Login] session saved after QR login")
			}
		}
	}

	logger.Info("[Login] getting current user info...")
	self, err := bot.GetCurrentUser()
	if err != nil {
		logger.Error("[Login] failed to get current user after successful login", "err", err)
		return fmt.Errorf("get current user: %w", err)
	}

	b.mu.Lock()
	b.self = self
	b.alive = true
	b.mu.Unlock()

	userInfo := types.UserInfo{
		ID:       self.UserName,
		Nickname: self.NickName,
		WxID:     self.UserName,
	}

	logger.Info("[Login] login successful", "nickname", self.NickName, "username", self.UserName)
	if b.OnLogin != nil {
		logger.Info("[Login] invoking OnLogin callback")
		b.OnLogin(userInfo)
	}

	go func() {
		defer func() {
			if r := recover(); r != nil {
				logger.Error("[Login] Block goroutine panic", "panic", r)
			}
		}()
		logger.Info("[Login] bot.Block() started, monitoring session")
		bot.Block()
		b.mu.Lock()
		b.alive = false
		b.mu.Unlock()
		logger.Info("[Login] bot session ended (Block returned)")
		if b.OnLogout != nil {
			b.OnLogout()
		}
	}()

	return nil
}

func (b *RealBot) GetCurrentUser() (types.UserInfo, error) {
	b.mu.RLock()
	defer b.mu.RUnlock()
	if b.self == nil {
		return types.UserInfo{}, fmt.Errorf("not logged in")
	}
	return types.UserInfo{
		ID:       b.self.UserName,
		Nickname: b.self.NickName,
		WxID:     b.self.UserName,
	}, nil
}

func (b *RealBot) Logout() error {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.bot != nil {
		b.bot.Logout()
	}
	b.alive = false
	return nil
}

func (b *RealBot) IsAlive() bool {
	b.mu.RLock()
	defer b.mu.RUnlock()
	return b.alive
}

func (b *RealBot) GetSelf() *openwechat.Self {
	b.mu.RLock()
	defer b.mu.RUnlock()
	return b.self
}

func (b *RealBot) GetBot() *openwechat.Bot {
	b.mu.RLock()
	defer b.mu.RUnlock()
	return b.bot
}

func (b *RealBot) Friends() (openwechat.Friends, error) {
	self := b.GetSelf()
	if self == nil {
		return nil, fmt.Errorf("not logged in")
	}
	return self.Friends()
}

func (b *RealBot) Groups() (openwechat.Groups, error) {
	self := b.GetSelf()
	if self == nil {
		return nil, fmt.Errorf("not logged in")
	}
	return self.Groups()
}

// SendTextByUsername sends a text message to any user/group by UserName using low-level API.
func (b *RealBot) SendTextByUsername(toUsername, text string) (*openwechat.SentMessage, error) {
	b.mu.RLock()
	bot := b.bot
	self := b.self
	b.mu.RUnlock()
	if bot == nil || self == nil {
		return nil, fmt.Errorf("not logged in")
	}
	msg := openwechat.NewTextSendMessage(text, self.UserName, toUsername)
	opt := &openwechat.CallerWebWxSendMsgOptions{
		LoginInfo:   bot.Storage.LoginInfo,
		BaseRequest: bot.Storage.Request,
		Message:     msg,
	}
	return bot.Caller.WebWxSendMsg(bot.Context(), opt)
}

// SendImageByUsername sends an image to any user/group by UserName.
func (b *RealBot) SendImageByUsername(toUsername, imagePath string) (*openwechat.SentMessage, error) {
	b.mu.RLock()
	bot := b.bot
	self := b.self
	b.mu.RUnlock()
	if bot == nil || self == nil {
		return nil, fmt.Errorf("not logged in")
	}
	f, err := os.Open(imagePath)
	if err != nil {
		return nil, fmt.Errorf("open image: %w", err)
	}
	defer f.Close()

	opt := &openwechat.CallerWebWxSendImageMsgOptions{
		LoginInfo:    bot.Storage.LoginInfo,
		BaseRequest:  bot.Storage.Request,
		FromUserName: self.UserName,
		ToUserName:   toUsername,
	}
	return bot.Caller.WebWxSendImageMsg(bot.Context(), f, opt)
}

// SendFileByUsername sends a file to any user/group by UserName.
func (b *RealBot) SendFileByUsername(toUsername, filePath string) (*openwechat.SentMessage, error) {
	b.mu.RLock()
	bot := b.bot
	self := b.self
	b.mu.RUnlock()
	if bot == nil || self == nil {
		return nil, fmt.Errorf("not logged in")
	}
	f, err := os.Open(filePath)
	if err != nil {
		return nil, fmt.Errorf("open file: %w", err)
	}
	defer f.Close()

	opt := &openwechat.CallerWebWxSendFileOptions{
		LoginInfo:    bot.Storage.LoginInfo,
		BaseRequest:  bot.Storage.Request,
		FromUserName: self.UserName,
		ToUserName:   toUsername,
	}
	return bot.Caller.WebWxSendFile(bot.Context(), f, opt)
}

func (b *RealBot) StoreFriendRequest(fromID string, msg *openwechat.Message) {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.pendingFriendRequests[fromID] = msg
}

func (b *RealBot) AgreeFriendRequest(fromID string) error {
	b.mu.Lock()
	msg, ok := b.pendingFriendRequests[fromID]
	if ok {
		delete(b.pendingFriendRequests, fromID)
	}
	b.mu.Unlock()
	if !ok {
		return fmt.Errorf("no pending friend request from %s", fromID)
	}
	_, err := msg.Agree("")
	return err
}

func (b *RealBot) SendVideoByUsername(toUsername, videoPath string) (*openwechat.SentMessage, error) {
	b.mu.RLock()
	bot := b.bot
	self := b.self
	b.mu.RUnlock()
	if bot == nil || self == nil {
		return nil, fmt.Errorf("not logged in")
	}
	f, err := os.Open(videoPath)
	if err != nil {
		return nil, fmt.Errorf("open video: %w", err)
	}
	defer f.Close()

	opt := &openwechat.CallerWebWxSendAppMsgOptions{
		LoginInfo:    bot.Storage.LoginInfo,
		BaseRequest:  bot.Storage.Request,
		FromUserName: self.UserName,
		ToUserName:   toUsername,
	}
	return bot.Caller.WebWxSendVideoMsg(bot.Context(), f, opt)
}

func (b *RealBot) InviteToGroup(groupUsername string, friendUsernames []string) error {
	self := b.GetSelf()
	if self == nil {
		return fmt.Errorf("not logged in")
	}
	groups, err := self.Groups()
	if err != nil {
		return fmt.Errorf("get groups: %w", err)
	}
	var targetGroup *openwechat.Group
	for _, g := range groups {
		if g.UserName == groupUsername {
			targetGroup = g
			break
		}
	}
	if targetGroup == nil {
		return fmt.Errorf("group not found: %s", groupUsername)
	}
	friends, err := self.Friends()
	if err != nil {
		return fmt.Errorf("get friends: %w", err)
	}
	var toInvite openwechat.Friends
	for _, f := range friends {
		for _, un := range friendUsernames {
			if f.UserName == un {
				toInvite = append(toInvite, f)
			}
		}
	}
	if len(toInvite) == 0 {
		return fmt.Errorf("no matching friends to invite")
	}
	return targetGroup.AddFriendsIn(toInvite...)
}

// StoreSentMessage stores a sent message for potential revocation.
func (b *RealBot) StoreSentMessage(dbMsgID int64, sentMsg *openwechat.SentMessage) {
	if sentMsg == nil {
		return
	}
	b.sentMsgMu.Lock()
	defer b.sentMsgMu.Unlock()
	b.sentMessages[dbMsgID] = sentMsg
	logger.Info("[StoreSentMessage] stored", "dbMsgID", dbMsgID, "clientMsgId", sentMsg.ClientMsgId, "svrMsgId", sentMsg.MsgId)
	// Prune old entries (keep last 200)
	if len(b.sentMessages) > 200 {
		for k := range b.sentMessages {
			delete(b.sentMessages, k)
			if len(b.sentMessages) <= 150 {
				break
			}
		}
	}
}

// RevokeMessage revokes a sent message by its DB message ID.
func (b *RealBot) RevokeMessage(dbMsgID int64) error {
	b.sentMsgMu.Lock()
	sentMsg, ok := b.sentMessages[dbMsgID]
	if ok {
		delete(b.sentMessages, dbMsgID)
	}
	b.sentMsgMu.Unlock()
	logger.Info("[RevokeMessage] lookup", "dbMsgID", dbMsgID, "found", ok)
	if !ok || sentMsg == nil {
		return fmt.Errorf("sent message not found or too old to revoke")
	}
	if !sentMsg.CanRevoke() {
		return fmt.Errorf("message can no longer be revoked (>2 minutes)")
	}
	b.mu.RLock()
	bot := b.bot
	b.mu.RUnlock()
	if bot == nil {
		return fmt.Errorf("not logged in")
	}
	// 直接调底层 API，避免 sentMsg.self 为 nil 导致 panic
	err := bot.Caller.WebWxRevokeMsg(bot.Context(), sentMsg, bot.Storage.Request)
	logger.Info("[RevokeMessage] result", "dbMsgID", dbMsgID, "err", err)
	return err
}

// FileHelper returns the file helper contact (文件传输助手).
func (b *RealBot) FileHelper() string {
	return "filehelper"
}

// SetRemarkName sets a friend's remark name via openwechat.
func (b *RealBot) SetRemarkName(friendUsername, remark string) error {
	self := b.GetSelf()
	if self == nil {
		return fmt.Errorf("not logged in")
	}
	friends, err := self.Friends()
	if err != nil {
		return fmt.Errorf("get friends: %w", err)
	}
	for _, f := range friends {
		if f.UserName == friendUsername {
			return f.SetRemarkName(remark)
		}
	}
	return fmt.Errorf("friend not found: %s", friendUsername)
}

// MarkAsRead marks a message as read via openwechat.
func (b *RealBot) MarkAsRead(msg *openwechat.Message) error {
	if msg == nil {
		return fmt.Errorf("nil message")
	}
	return msg.AsRead()
}

// SaveAvatar downloads a user's avatar to the specified path.
func (b *RealBot) SaveAvatar(username, savePath string) error {
	self := b.GetSelf()
	if self == nil {
		return fmt.Errorf("not logged in")
	}

	members, err := self.Members()
	if err != nil {
		return fmt.Errorf("get members: %w", err)
	}
	for _, m := range members {
		if m.UserName == username {
			dir := filepath.Dir(savePath)
			if err := os.MkdirAll(dir, 0755); err != nil {
				return err
			}
			return m.SaveAvatar(savePath)
		}
	}
	return fmt.Errorf("user not found: %s", username)
}

// SaveAvatarByResponse downloads avatar using GetAvatarResponse for a given username.
func (b *RealBot) SaveAvatarByResponse(username, savePath string) error {
	self := b.GetSelf()
	if self == nil {
		return fmt.Errorf("not logged in")
	}
	members, err := self.Members()
	if err != nil {
		return fmt.Errorf("get members: %w", err)
	}
	for _, m := range members {
		if m.UserName == username {
			resp, err := m.GetAvatarResponse()
			if err != nil {
				return err
			}
			defer resp.Body.Close()
			dir := filepath.Dir(savePath)
			if err := os.MkdirAll(dir, 0755); err != nil {
				return err
			}
			f, err := os.Create(savePath)
			if err != nil {
				return err
			}
			defer f.Close()
			_, err = io.Copy(f, resp.Body)
			return err
		}
	}
	return fmt.Errorf("user not found: %s", username)
}

// SendEmoticonByUsername sends an emoticon to a user/group.
// md5 is the emoticon md5 hash; if empty, filePath must be provided.
func (b *RealBot) SendEmoticonByUsername(toUsername, md5 string, filePath string) error {
	b.mu.RLock()
	bot := b.bot
	self := b.self
	b.mu.RUnlock()
	if bot == nil || self == nil {
		return fmt.Errorf("not logged in")
	}

	var reader io.Reader
	if filePath != "" {
		f, err := os.Open(filePath)
		if err != nil {
			return fmt.Errorf("open emoticon: %w", err)
		}
		defer f.Close()
		reader = f
	}

	opt := &openwechat.CallerWebWxSendAppMsgOptions{
		LoginInfo:    bot.Storage.LoginInfo,
		BaseRequest:  bot.Storage.Request,
		FromUserName: self.UserName,
		ToUserName:   toUsername,
	}
	_, err := bot.Caller.WebWxSendEmoticon(bot.Context(), md5, reader, opt)
	return err
}

// CreateGroup creates a new group with the given friends.
func (b *RealBot) CreateGroup(topic string, friendUsernames []string) (string, error) {
	self := b.GetSelf()
	if self == nil {
		return "", fmt.Errorf("not logged in")
	}
	friends, err := self.Friends()
	if err != nil {
		return "", fmt.Errorf("get friends: %w", err)
	}
	var toAdd []*openwechat.Friend
	for _, f := range friends {
		for _, un := range friendUsernames {
			if f.UserName == un {
				toAdd = append(toAdd, f)
			}
		}
	}
	if len(toAdd) < 2 {
		return "", fmt.Errorf("need at least 2 friends to create a group")
	}
	group, err := self.CreateGroup(topic, toAdd...)
	if err != nil {
		return "", err
	}
	return group.UserName, nil
}

// PinUser pins or unpins a user/group in the WeChat server side.
func (b *RealBot) PinUser(username string, pin bool) error {
	self := b.GetSelf()
	if self == nil {
		return fmt.Errorf("not logged in")
	}
	members, err := self.Members()
	if err != nil {
		return fmt.Errorf("get members: %w", err)
	}
	for _, m := range members {
		if m.UserName == username {
			if pin {
				return m.Pin()
			}
			return m.UnPin()
		}
	}
	return fmt.Errorf("user not found: %s", username)
}

// DumpHotReloadStorage proactively saves hot reload session data.
func (b *RealBot) DumpHotReloadStorage() error {
	bot := b.GetBot()
	if bot == nil {
		logger.Warn("[DumpHotReload] skipped: bot is nil (not logged in)")
		return fmt.Errorf("not logged in")
	}
	logger.Info("[DumpHotReload] saving session data...")
	if err := bot.DumpHotReloadStorage(); err != nil {
		logger.Error("[DumpHotReload] failed to save", "err", err)
		return err
	}
	logger.Info("[DumpHotReload] session data saved successfully")
	return nil
}

// ParseCardMessage parses a card (business card) message.
func ParseCardMessage(msg *openwechat.Message) (nickname, alias, province, city, smallHeadImg string, err error) {
	card, e := msg.Card()
	if e != nil {
		return "", "", "", "", "", e
	}
	return card.NickName, card.Alias, card.Province, card.City, card.SmallHeadImgUrl, nil
}

// FriendAddInfo holds parsed friend add request data.
type FriendAddInfo struct {
	FromNickName string
	Alias        string
	Content      string
	Province     string
	City         string
	HeadImgURL   string
}

// ParseFriendAddMessage parses a friend request message.
func ParseFriendAddMessage(msg *openwechat.Message) (*FriendAddInfo, error) {
	fam, e := msg.FriendAddMessageContent()
	if e != nil {
		return nil, e
	}
	return &FriendAddInfo{
		FromNickName: fam.FromNickName,
		Alias:        fam.Alias,
		Content:      fam.Content,
		Province:     fam.Province,
		City:         fam.City,
		HeadImgURL:   fam.BigHeadImgUrl,
	}, nil
}

// GetEmojiText returns an emoji text by name from openwechat.Emoji (all 108).
func GetEmojiText(name string) string {
	if text, ok := fullEmojiMap[name]; ok {
		return text
	}
	return ""
}

var fullEmojiMap = map[string]string{
	"Smile": openwechat.Emoji.Smile, "Grimace": openwechat.Emoji.Grimace,
	"Drool": openwechat.Emoji.Drool, "Scowl": openwechat.Emoji.Scowl,
	"CoolGuy": openwechat.Emoji.CoolGuy, "Sob": openwechat.Emoji.Sob,
	"Shy": openwechat.Emoji.Shy, "Silent": openwechat.Emoji.Silent,
	"Sleep": openwechat.Emoji.Sleep, "Cry": openwechat.Emoji.Cry,
	"Awkward": openwechat.Emoji.Awkward, "Angry": openwechat.Emoji.Angry,
	"Tongue": openwechat.Emoji.Tongue, "Grin": openwechat.Emoji.Grin,
	"Surprise": openwechat.Emoji.Surprise, "Frown": openwechat.Emoji.Frown,
	"Ruthless": openwechat.Emoji.Ruthless, "Blush": openwechat.Emoji.Blush,
	"Scream": openwechat.Emoji.Scream, "Puke": openwechat.Emoji.Puke,
	"Chuckle": openwechat.Emoji.Chuckle, "Joyful": openwechat.Emoji.Joyful,
	"Slight": openwechat.Emoji.Slight, "Smug": openwechat.Emoji.Smug,
	"Hungry": openwechat.Emoji.Hungry, "Drowsy": openwechat.Emoji.Drowsy,
	"Panic": openwechat.Emoji.Panic, "Sweat": openwechat.Emoji.Sweat,
	"Laugh": openwechat.Emoji.Laugh, "Commando": openwechat.Emoji.Commando,
	"Determined": openwechat.Emoji.Determined, "Scold": openwechat.Emoji.Scold,
	"Shocked": openwechat.Emoji.Shocked, "Shhh": openwechat.Emoji.Shhh,
	"Dizzy": openwechat.Emoji.Dizzy, "Tormented": openwechat.Emoji.Tormented,
	"Toasted": openwechat.Emoji.Toasted, "Skull": openwechat.Emoji.Skull,
	"Hammer": openwechat.Emoji.Hammer, "Wave": openwechat.Emoji.Wave,
	"Speechless": openwechat.Emoji.Speechless, "NosePick": openwechat.Emoji.NosePick,
	"Clap": openwechat.Emoji.Clap, "Shame": openwechat.Emoji.Shame,
	"Trick": openwechat.Emoji.Trick, "BahL": openwechat.Emoji.BahL,
	"BahR": openwechat.Emoji.BahR, "Yawn": openwechat.Emoji.Yawn,
	"PoohPooh": openwechat.Emoji.PoohPooh, "Shrunken": openwechat.Emoji.Shrunken,
	"TearingUp": openwechat.Emoji.TearingUp, "Sly": openwechat.Emoji.Sly,
	"Kiss": openwechat.Emoji.Kiss, "Wrath": openwechat.Emoji.Wrath,
	"Whimper": openwechat.Emoji.Whimper, "Cleaver": openwechat.Emoji.Cleaver,
	"Watermelon": openwechat.Emoji.Watermelon, "Beer": openwechat.Emoji.Beer,
	"Basketball": openwechat.Emoji.Basketball, "PingPong": openwechat.Emoji.PingPong,
	"Coffee": openwechat.Emoji.Coffee, "Rice": openwechat.Emoji.Rice,
	"Pig": openwechat.Emoji.Pig, "Rose": openwechat.Emoji.Rose,
	"Wilt": openwechat.Emoji.Wilt, "Lips": openwechat.Emoji.Lips,
	"Heart": openwechat.Emoji.Heart, "BrokenHeart": openwechat.Emoji.BrokenHeart,
	"Cake": openwechat.Emoji.Cake, "Lightning": openwechat.Emoji.Lightning,
	"Bomb": openwechat.Emoji.Bomb, "Dagger": openwechat.Emoji.Dagger,
	"Soccer": openwechat.Emoji.Soccer, "Ladybug": openwechat.Emoji.Ladybug,
	"Poop": openwechat.Emoji.Poop, "Moon": openwechat.Emoji.Moon,
	"Sun": openwechat.Emoji.Sun, "Gift": openwechat.Emoji.Gift,
	"Hug": openwechat.Emoji.Hug, "ThumbsUp": openwechat.Emoji.ThumbsUp,
	"ThumbsDown": openwechat.Emoji.ThumbsDown, "Shake": openwechat.Emoji.Shake,
	"Peace": openwechat.Emoji.Peace, "Fight": openwechat.Emoji.Fight,
	"Beckon": openwechat.Emoji.Beckon, "Fist": openwechat.Emoji.Fist,
	"Pinky": openwechat.Emoji.Pinky, "RockOn": openwechat.Emoji.RockOn,
	"Nuhuh": openwechat.Emoji.Nuhuh, "OK": openwechat.Emoji.OK,
	"InLove": openwechat.Emoji.InLove, "Blowkiss": openwechat.Emoji.Blowkiss,
	"Waddle": openwechat.Emoji.Waddle, "Tremble": openwechat.Emoji.Tremble,
	"Aaagh": openwechat.Emoji.Aaagh, "Twirl": openwechat.Emoji.Twirl,
	"Kotow": openwechat.Emoji.Kotow, "Dramatic": openwechat.Emoji.Dramatic,
	"JumpRope": openwechat.Emoji.JumpRope, "Surrender": openwechat.Emoji.Surrender,
	"Hooray": openwechat.Emoji.Hooray, "Meditate": openwechat.Emoji.Meditate,
	"Smooch": openwechat.Emoji.Smooch, "TaiChiL": openwechat.Emoji.TaiChiL,
	"TaiChiR": openwechat.Emoji.TaiChiR, "Hey": openwechat.Emoji.Hey,
	"Facepalm": openwechat.Emoji.Facepalm, "Smirk": openwechat.Emoji.Smirk,
	"Smart": openwechat.Emoji.Smart, "Moue": openwechat.Emoji.Moue,
	"Yeah": openwechat.Emoji.Yeah, "Tea": openwechat.Emoji.Tea,
	"Packet": openwechat.Emoji.Packet, "Candle": openwechat.Emoji.Candle,
	"Blessing": openwechat.Emoji.Blessing, "Chick": openwechat.Emoji.Chick,
	"Onlooker": openwechat.Emoji.Onlooker, "GoForIt": openwechat.Emoji.GoForIt,
	"Sweats": openwechat.Emoji.Sweats, "OMG": openwechat.Emoji.OMG,
	"Emm": openwechat.Emoji.Emm, "Respect": openwechat.Emoji.Respect,
	"Doge": openwechat.Emoji.Doge, "NoProb": openwechat.Emoji.NoProb,
	"MyBad": openwechat.Emoji.MyBad, "KeepFighting": openwechat.Emoji.KeepFighting,
	"Wow": openwechat.Emoji.Wow, "Rich": openwechat.Emoji.Rich,
	"Broken": openwechat.Emoji.Broken, "Hurt": openwechat.Emoji.Hurt,
	"Sigh": openwechat.Emoji.Sigh, "LetMeSee": openwechat.Emoji.LetMeSee,
	"Awesome": openwechat.Emoji.Awesome, "Boring": openwechat.Emoji.Boring,
}

// ListEmojiNames returns all 108 available emoji names.
func ListEmojiNames() []string {
	names := make([]string, 0, len(fullEmojiMap))
	for name := range fullEmojiMap {
		names = append(names, name)
	}
	return names
}

func (b *RealBot) handleMessage(msg *openwechat.Message) {
	defer func() {
		if r := recover(); r != nil {
			logger.Error("[handleMessage] panic recovered", "panic", r)
		}
	}()
	if b.OnMessage == nil {
		return
	}

	wcMsg := b.convertMessage(msg)
	if wcMsg != nil {
		logger.Debug("[Message] received", "type", wcMsg.MsgType, "from", wcMsg.SenderNickname,
			"isGroup", wcMsg.IsGroup, "isSelf", wcMsg.IsSelf, "convID", wcMsg.FromUserName)
		b.OnMessage(wcMsg)
	}
}

func (b *RealBot) convertMessage(msg *openwechat.Message) *WeChatMessage {
	wcMsg := &WeChatMessage{
		MsgID:   msg.MsgId,
		Content: msg.Content,
		RawMsg:  msg,
	}

	sender, err := msg.Sender()
	if err == nil {
		wcMsg.SenderID = sender.UserName
		wcMsg.SenderNickname = sender.NickName
		// 公众号判断：VerifyFlag 8/24/136
		vf := sender.VerifyFlag
		wcMsg.IsOfficial = !msg.IsSendByGroup() && (vf == 8 || vf == 24 || vf == 136)
	}

	wcMsg.FromUserName = msg.FromUserName
	wcMsg.ToUserName = msg.ToUserName

	self := b.GetSelf()
	if self != nil {
		wcMsg.IsSelf = msg.FromUserName == self.UserName
	}

	if msg.IsSendByGroup() {
		wcMsg.IsGroup = true
		wcMsg.GroupID = msg.FromUserName
		if wcMsg.IsSelf {
			wcMsg.GroupID = msg.ToUserName
		}
		if sender != nil {
			wcMsg.GroupName = sender.NickName
		}
		senderInGroup, err := msg.SenderInGroup()
		if err == nil {
			wcMsg.SenderID = senderInGroup.UserName
			wcMsg.SenderNickname = senderInGroup.NickName
			if self != nil {
				wcMsg.IsSelf = senderInGroup.UserName == self.UserName
			}
		}
	}

	wcMsg.ExtraData = make(map[string]string)

	// Detect @me messages in groups
	if msg.IsAt() {
		wcMsg.IsAt = true
		wcMsg.ExtraData["is_at"] = "true"
	}

	// Convert HTML emoji spans to Unicode characters
	wcMsg.Content = openwechat.FormatEmoji(wcMsg.Content)

	switch {
	case msg.IsFriendAdd():
		wcMsg.MsgType = MsgTypeFriendAdd
		if info, err := ParseFriendAddMessage(msg); err == nil {
			wcMsg.ExtraData["verify_content"] = info.Content
			wcMsg.ExtraData["from_nickname"] = info.FromNickName
			wcMsg.ExtraData["from_alias"] = info.Alias
			wcMsg.Content = fmt.Sprintf("[好友请求] %s: %s", info.FromNickName, info.Content)
		}
		if b.OnFriendAdd != nil {
			b.OnFriendAdd(msg)
		}
	case msg.IsRecalled():
		wcMsg.MsgType = MsgTypeRecalled
	case msg.IsLocation():
		wcMsg.MsgType = MsgTypeLocation
		wcMsg.Content = msg.Content
		if msg.Url != "" {
			wcMsg.Content = msg.Content + "\n" + msg.Url
		}
	case msg.IsCard():
		wcMsg.MsgType = MsgTypeCard
		if nick, alias, province, city, headImg, err := ParseCardMessage(msg); err == nil {
			wcMsg.ExtraData["card_nickname"] = nick
			wcMsg.ExtraData["card_alias"] = alias
			wcMsg.ExtraData["card_province"] = province
			wcMsg.ExtraData["card_city"] = city
			wcMsg.ExtraData["card_avatar"] = headImg
			wcMsg.Content = fmt.Sprintf("[名片] %s", nick)
			if alias != "" {
				wcMsg.Content = fmt.Sprintf("[名片] %s (微信号: %s)", nick, alias)
			}
		}
	case msg.IsEmoticon():
		wcMsg.MsgType = MsgTypeEmoticon
	case msg.IsSendRedPacket():
		wcMsg.MsgType = MsgTypeRedPacket
	case msg.IsReceiveRedPacket():
		wcMsg.MsgType = MsgTypeRedPacket
		wcMsg.ExtraData["red_packet_type"] = "receive"
	case msg.IsTransferAccounts():
		wcMsg.MsgType = MsgTypeTransfer
	case msg.IsArticle():
		wcMsg.MsgType = MsgTypeArticle
		if data, err := msg.MediaData(); err == nil && data != nil {
			wcMsg.ExtraData["article_title"] = data.AppMsg.Title
			wcMsg.ExtraData["article_url"] = data.AppMsg.URL
			wcMsg.ExtraData["article_desc"] = data.AppMsg.Des
			wcMsg.Content = fmt.Sprintf("[文章] %s", data.AppMsg.Title)
		}
	case msg.IsVoipInvite():
		wcMsg.MsgType = MsgTypeVoipInvite
		wcMsg.Content = "[语音/视频通话]"
	case msg.IsRenameGroup():
		wcMsg.MsgType = MsgTypeGroupRename
	case msg.IsTickled():
		wcMsg.MsgType = MsgTypeTickle
		if msg.IsTickledMe() {
			wcMsg.ExtraData["tickled_me"] = "true"
		}
	case msg.IsText():
		wcMsg.MsgType = MsgTypeText
	case msg.IsPicture():
		wcMsg.MsgType = MsgTypeImage
	case msg.IsVoice():
		wcMsg.MsgType = MsgTypeVoice
	case msg.IsVideo():
		wcMsg.MsgType = MsgTypeVideo
	case msg.IsMedia():
		wcMsg.MsgType = MsgTypeFile
		if data, err := msg.MediaData(); err == nil && data != nil {
			wcMsg.ExtraData["file_name"] = data.AppMsg.Title
			wcMsg.ExtraData["file_desc"] = data.AppMsg.Des
		}
	case msg.IsSystem():
		wcMsg.MsgType = MsgTypeSystem
		if msg.IsJoinGroup() {
			wcMsg.Content = msg.Content
		}
	default:
		wcMsg.MsgType = MsgTypeText
	}

	return wcMsg
}

