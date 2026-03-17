package wechat

import (
	"fmt"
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
	GroupID        string
	GroupName      string
	IsSelf         bool
	MsgType        MsgType
	RawMsg         *openwechat.Message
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
	MsgTypeEmoticon MsgType = "emoticon"
)

func NewRealBot(cfg *config.Config) *RealBot {
	return &RealBot{
		cfg:                   cfg,
		pendingFriendRequests: make(map[string]*openwechat.Message),
	}
}

func (b *RealBot) createBot() *openwechat.Bot {
	if b.cfg.Login.DesktopMode {
		return openwechat.DefaultBot(openwechat.Desktop)
	}
	return openwechat.DefaultBot()
}

func (b *RealBot) Login() error {
	b.mu.Lock()
	bot := b.createBot()
	b.bot = bot
	b.mu.Unlock()

	bot.UUIDCallback = func(uuid string) {
		// GetQrcodeUrl 返回的是展示二维码图片的网页 (qrcode/xxx)，
		// 微信扫码识别的是登录链接 (l/xxx)，TUI 需要后者来生成 QR 码。
		loginURL := "https://login.weixin.qq.com/l/" + uuid
		logger.Info("QR code login URL generated", "url", loginURL)
		if b.OnQrCode != nil {
			b.OnQrCode(loginURL)
		}
	}

	bot.ScanCallBack = func(_ openwechat.CheckLoginResponse) {
		logger.Info("QR code scanned, waiting for confirmation")
		if b.OnScanned != nil {
			b.OnScanned()
		}
	}

	bot.LoginCallBack = func(_ openwechat.CheckLoginResponse) {
		logger.Info("Login confirmed")
		if b.OnConfirmed != nil {
			b.OnConfirmed()
		}
	}

	bot.MessageHandler = b.handleMessage

	hotStoragePath := b.resolveHotStoragePath()

	if b.cfg.Login.HotLoginEnabled && hotStoragePath != "" {
		storage, err := NewFileHotReloadStorage(hotStoragePath)
		if err == nil {
			b.storage = storage
		} else {
			logger.Warn("Failed to create hot reload storage, will use normal login", "err", err)
		}
	}

	var loginErr error
	if b.storage != nil && b.cfg.Login.PushLoginEnabled {
		logger.Info("Attempting push login (no QR scan needed)")
		loginErr = bot.PushLogin(b.storage, openwechat.NewRetryLoginOption())
		if loginErr != nil {
			logger.Warn("Push login failed, falling back to hot login", "err", loginErr)
			loginErr = bot.HotLogin(b.storage, openwechat.NewRetryLoginOption())
		}
	} else if b.storage != nil && b.cfg.Login.HotLoginEnabled {
		logger.Info("Attempting hot login")
		loginErr = bot.HotLogin(b.storage, openwechat.NewRetryLoginOption())
	} else {
		logger.Info("Using standard QR code login")
		loginErr = bot.Login()
	}

	if loginErr != nil {
		return fmt.Errorf("wechat login: %w", loginErr)
	}

	self, err := bot.GetCurrentUser()
	if err != nil {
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

	logger.Info("WeChat login successful", "nickname", self.NickName, "username", self.UserName)
	if b.OnLogin != nil {
		b.OnLogin(userInfo)
	}

	go func() {
		bot.Block()
		b.mu.Lock()
		b.alive = false
		b.mu.Unlock()
		logger.Info("WeChat bot session ended")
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
func (b *RealBot) SendTextByUsername(toUsername, text string) error {
	b.mu.RLock()
	bot := b.bot
	self := b.self
	b.mu.RUnlock()
	if bot == nil || self == nil {
		return fmt.Errorf("not logged in")
	}
	msg := openwechat.NewTextSendMessage(text, self.UserName, toUsername)
	opt := &openwechat.CallerWebWxSendMsgOptions{
		LoginInfo:   bot.Storage.LoginInfo,
		BaseRequest: bot.Storage.Request,
		Message:     msg,
	}
	_, err := bot.Caller.WebWxSendMsg(bot.Context(), opt)
	return err
}

// SendImageByUsername sends an image to any user/group by UserName.
func (b *RealBot) SendImageByUsername(toUsername, imagePath string) error {
	b.mu.RLock()
	bot := b.bot
	self := b.self
	b.mu.RUnlock()
	if bot == nil || self == nil {
		return fmt.Errorf("not logged in")
	}
	f, err := os.Open(imagePath)
	if err != nil {
		return fmt.Errorf("open image: %w", err)
	}
	defer f.Close()

	opt := &openwechat.CallerWebWxSendImageMsgOptions{
		LoginInfo:    bot.Storage.LoginInfo,
		BaseRequest:  bot.Storage.Request,
		FromUserName: self.UserName,
		ToUserName:   toUsername,
	}
	_, err = bot.Caller.WebWxSendImageMsg(bot.Context(), f, opt)
	return err
}

// SendFileByUsername sends a file to any user/group by UserName.
func (b *RealBot) SendFileByUsername(toUsername, filePath string) error {
	b.mu.RLock()
	bot := b.bot
	self := b.self
	b.mu.RUnlock()
	if bot == nil || self == nil {
		return fmt.Errorf("not logged in")
	}
	f, err := os.Open(filePath)
	if err != nil {
		return fmt.Errorf("open file: %w", err)
	}
	defer f.Close()

	opt := &openwechat.CallerWebWxSendFileOptions{
		LoginInfo:    bot.Storage.LoginInfo,
		BaseRequest:  bot.Storage.Request,
		FromUserName: self.UserName,
		ToUserName:   toUsername,
	}
	_, err = bot.Caller.WebWxSendFile(bot.Context(), f, opt)
	return err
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

func (b *RealBot) SendVideoByUsername(toUsername, videoPath string) error {
	b.mu.RLock()
	bot := b.bot
	self := b.self
	b.mu.RUnlock()
	if bot == nil || self == nil {
		return fmt.Errorf("not logged in")
	}
	f, err := os.Open(videoPath)
	if err != nil {
		return fmt.Errorf("open video: %w", err)
	}
	defer f.Close()

	opt := &openwechat.CallerWebWxSendAppMsgOptions{
		LoginInfo:    bot.Storage.LoginInfo,
		BaseRequest:  bot.Storage.Request,
		FromUserName: self.UserName,
		ToUserName:   toUsername,
	}
	_, err = bot.Caller.WebWxSendVideoMsg(bot.Context(), f, opt)
	return err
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

// FileHelper returns the file helper contact (文件传输助手).
func (b *RealBot) FileHelper() string {
	return "filehelper"
}

func (b *RealBot) handleMessage(msg *openwechat.Message) {
	if b.OnMessage == nil {
		return
	}

	wcMsg := b.convertMessage(msg)
	if wcMsg != nil {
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
		if sender != nil {
			wcMsg.GroupName = sender.NickName
		}
		senderInGroup, err := msg.SenderInGroup()
		if err == nil {
			wcMsg.SenderID = senderInGroup.UserName
			wcMsg.SenderNickname = senderInGroup.NickName
		}
	}

	switch {
	case msg.IsLocation():
		wcMsg.MsgType = MsgTypeLocation
		wcMsg.Content = msg.Content
		if msg.Url != "" {
			wcMsg.Content = msg.Content + "\n" + msg.Url
		}
	case msg.IsCard():
		wcMsg.MsgType = MsgTypeCard
	case msg.IsEmoticon():
		wcMsg.MsgType = MsgTypeEmoticon
	case msg.IsSendRedPacket():
		wcMsg.MsgType = MsgTypeRedPacket
	case msg.IsTransferAccounts():
		wcMsg.MsgType = MsgTypeTransfer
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
	case msg.IsTickled():
		wcMsg.MsgType = MsgTypeTickle
	case msg.IsSystem():
		wcMsg.MsgType = MsgTypeSystem
		if msg.IsJoinGroup() {
			wcMsg.Content = msg.Content
		}
	default:
		wcMsg.MsgType = MsgTypeText
	}

	if msg.IsFriendAdd() && b.OnFriendAdd != nil {
		b.OnFriendAdd(msg)
	}

	return wcMsg
}

func (b *RealBot) resolveHotStoragePath() string {
	p := b.cfg.Login.HotStorageFile
	if p == "" {
		return ""
	}
	p = config.ExpandPath(p)
	dir := filepath.Dir(p)
	if err := os.MkdirAll(dir, 0755); err != nil {
		logger.Error("Failed to create hot storage dir", "dir", dir, "err", err)
		return ""
	}
	return p
}
