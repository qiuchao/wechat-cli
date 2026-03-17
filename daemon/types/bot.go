package types

type BotInterface interface {
	Login() error
	GetCurrentUser() (UserInfo, error)
	Logout() error
	IsAlive() bool
}

type UserInfo struct {
	ID       string
	Nickname string
	WxID     string
}

type SendTextFunc func(conversationID, text string) error
type SendImageFunc func(conversationID, imagePath string) error
type SendFileFunc func(conversationID, filePath string) error
