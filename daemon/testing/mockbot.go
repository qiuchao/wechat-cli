package testmode

import (
	"github.com/qiuchao/wechat-cli/daemon/config"
	"github.com/qiuchao/wechat-cli/daemon/types"
)

type MockBot struct {
	cfg   *config.TestingConfig
	alive bool
	user  types.UserInfo
}

func NewMockBot(cfg *config.TestingConfig) *MockBot {
	return &MockBot{
		cfg: cfg,
		user: types.UserInfo{
			ID:       "mock_self",
			Nickname: "测试用户",
			WxID:     "wxid_mock_test",
		},
	}
}

func (b *MockBot) Login() error {
	b.alive = true
	return nil
}

func (b *MockBot) GetCurrentUser() (types.UserInfo, error) {
	return b.user, nil
}

func (b *MockBot) Logout() error {
	b.alive = false
	return nil
}

func (b *MockBot) IsAlive() bool {
	return b.alive
}
