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
