package testmode

import (
	"encoding/json"
	"os"
)

type TestData struct {
	Users    []TestUser    `json:"users"`
	Groups   []TestGroup   `json:"groups"`
	Messages []TestMessage `json:"messages"`
}

type TestUser struct {
	ID        string `json:"id"`
	Name      string `json:"name"`
	Nickname  string `json:"nickname"`
	Remark    string `json:"remark"`
	Signature string `json:"signature"`
	Sex       int    `json:"sex"`
	Province  string `json:"province"`
	City      string `json:"city"`
}

type TestGroup struct {
	ID      string   `json:"id"`
	Name    string   `json:"name"`
	Members []string `json:"members"`
}

type TestMessage struct {
	From    string `json:"from"`
	To      string `json:"to"`
	Type    string `json:"type"`
	Content string `json:"content"`
}

func LoadTestData(path string) (*TestData, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return DefaultTestData(), nil
	}
	var td TestData
	if err := json.Unmarshal(data, &td); err != nil {
		return nil, err
	}
	return &td, nil
}

func DefaultTestData() *TestData {
	return &TestData{
		Users: []TestUser{
			{ID: "user_zhang", Name: "张三", Nickname: "张三"},
			{ID: "user_li", Name: "李四", Nickname: "李四"},
			{ID: "user_wang", Name: "王五", Nickname: "王五"},
			{ID: "user_zhao", Name: "赵六", Nickname: "赵六"},
		},
		Groups: []TestGroup{
			{ID: "group_work", Name: "工作群", Members: []string{"user_zhang", "user_li", "user_wang", "mock_self"}},
			{ID: "group_family", Name: "家人群", Members: []string{"user_zhao", "user_zhang", "mock_self"}},
		},
		Messages: []TestMessage{
			{From: "user_zhang", To: "mock_self", Type: "text", Content: "你好，在吗？"},
			{From: "user_li", To: "mock_self", Type: "text", Content: "明天开会记得带资料"},
			{From: "user_zhang", To: "group_work", Type: "text", Content: "项目进度更新一下"},
			{From: "user_wang", To: "group_work", Type: "text", Content: "好的，我来整理"},
			{From: "user_zhao", To: "group_family", Type: "text", Content: "周末回家吗？"},
			{From: "user_li", To: "mock_self", Type: "text", Content: "文件发你了，看一下"},
			{From: "user_zhang", To: "mock_self", Type: "text", Content: "收到，谢谢"},
			{From: "user_wang", To: "mock_self", Type: "text", Content: "下午有空吗？"},
		},
	}
}
