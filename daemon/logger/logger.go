package logger

import (
	"fmt"
	"log"
	"os"
	"strings"
	"sync"
	"time"
)

const (
	LevelDebug = iota
	LevelInfo
	LevelWarn
	LevelError
)

var (
	currentLevel = LevelInfo
	mu           sync.RWMutex
	output       = log.New(os.Stdout, "", 0)
)

func SetLevel(level string) {
	mu.Lock()
	defer mu.Unlock()
	switch strings.ToLower(level) {
	case "debug":
		currentLevel = LevelDebug
	case "info":
		currentLevel = LevelInfo
	case "warn", "warning":
		currentLevel = LevelWarn
	case "error":
		currentLevel = LevelError
	default:
		currentLevel = LevelInfo
	}
}

func Debug(msg string, args ...interface{}) {
	logAt(LevelDebug, "DEBUG", msg, args...)
}

func Info(msg string, args ...interface{}) {
	logAt(LevelInfo, "INFO", msg, args...)
}

func Warn(msg string, args ...interface{}) {
	logAt(LevelWarn, "WARN", msg, args...)
}

func Error(msg string, args ...interface{}) {
	logAt(LevelError, "ERROR", msg, args...)
}

func logAt(level int, label string, msg string, args ...interface{}) {
	mu.RLock()
	threshold := currentLevel
	mu.RUnlock()

	if level < threshold {
		return
	}

	ts := time.Now().Format("2006-01-02 15:04:05.000")

	var sb strings.Builder
	sb.WriteString(fmt.Sprintf("[%s] %-5s %s", ts, label, msg))

	for i := 0; i+1 < len(args); i += 2 {
		sb.WriteString(fmt.Sprintf(" %v=%v", args[i], args[i+1]))
	}
	if len(args)%2 != 0 {
		sb.WriteString(fmt.Sprintf(" %v", args[len(args)-1]))
	}

	output.Println(sb.String())
}
