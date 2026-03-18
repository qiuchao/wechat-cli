package wechat

import (
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"github.com/eatmoreapple/openwechat"
	"github.com/qiuchao/wechat-cli/daemon/logger"
)

type MediaDownloader struct {
	mediaDir    string
	concurrency int
	taskCh      chan *downloadTask
	wg          sync.WaitGroup
	stopCh      chan struct{}
	stopOnce    sync.Once
}

type downloadTask struct {
	msg        *openwechat.Message
	msgType    string
	accountID  string
	onComplete func(localPath string, fileSize int64, err error)
}

type MediaResult struct {
	LocalPath string
	FileSize  int64
	Err       error
}

func NewMediaDownloader(mediaDir string, concurrency int) *MediaDownloader {
	if concurrency <= 0 {
		concurrency = 3
	}
	if err := os.MkdirAll(mediaDir, 0755); err != nil {
		logger.Error("Failed to create media directory", "dir", mediaDir, "err", err)
	}
	md := &MediaDownloader{
		mediaDir:    mediaDir,
		concurrency: concurrency,
		taskCh:      make(chan *downloadTask, 100),
		stopCh:      make(chan struct{}),
	}
	md.start()
	return md
}

func (md *MediaDownloader) start() {
	for i := 0; i < md.concurrency; i++ {
		md.wg.Add(1)
		go md.worker(i)
	}
	logger.Info("Media downloader started", "concurrency", md.concurrency, "dir", md.mediaDir)
}

func (md *MediaDownloader) Stop() {
	md.stopOnce.Do(func() {
		close(md.stopCh)
		md.wg.Wait()
		logger.Info("Media downloader stopped")
	})
}

func (md *MediaDownloader) worker(id int) {
	defer md.wg.Done()
	for {
		select {
		case <-md.stopCh:
			return
		case task, ok := <-md.taskCh:
			if !ok {
				return
			}
			md.processTask(task)
		}
	}
}

func (md *MediaDownloader) DownloadAsync(msg *openwechat.Message, msgType, accountID string, onComplete func(localPath string, fileSize int64, err error)) {
	task := &downloadTask{
		msg:        msg,
		msgType:    msgType,
		accountID:  accountID,
		onComplete: onComplete,
	}
	select {
	case md.taskCh <- task:
	default:
		logger.Warn("Media download queue full, dropping task")
		if onComplete != nil {
			onComplete("", 0, fmt.Errorf("download queue full"))
		}
	}
}

func (md *MediaDownloader) DownloadSync(msg *openwechat.Message, msgType, accountID string) (string, int64, error) {
	done := make(chan MediaResult, 1)
	md.DownloadAsync(msg, msgType, accountID, func(localPath string, fileSize int64, err error) {
		done <- MediaResult{LocalPath: localPath, FileSize: fileSize, Err: err}
	})
	result := <-done
	return result.LocalPath, result.FileSize, result.Err
}

func (md *MediaDownloader) processTask(task *downloadTask) {
	var resp *http.Response
	var err error

	switch {
	case task.msg.IsPicture():
		resp, err = task.msg.GetPicture()
	case task.msg.IsVoice():
		resp, err = task.msg.GetVoice()
	case task.msg.IsVideo():
		resp, err = task.msg.GetVideo()
	case task.msg.IsMedia():
		resp, err = task.msg.GetMedia()
	default:
		if task.onComplete != nil {
			task.onComplete("", 0, fmt.Errorf("unsupported media type"))
		}
		return
	}

	if err != nil {
		logger.Error("Failed to get media", "err", err)
		if task.onComplete != nil {
			task.onComplete("", 0, err)
		}
		return
	}
	defer resp.Body.Close()

	contentType := resp.Header.Get("Content-Type")
	ext := md.guessExtension(task.msgType, contentType)
	subDir := filepath.Join(md.mediaDir, task.accountID, task.msgType)
	if err := os.MkdirAll(subDir, 0755); err != nil {
		if task.onComplete != nil {
			task.onComplete("", 0, fmt.Errorf("create dir: %w", err))
		}
		return
	}

	fileName := fmt.Sprintf("%d_%s%s", time.Now().UnixNano(), task.msg.MsgId, ext)
	localPath := filepath.Join(subDir, fileName)

	f, err := os.Create(localPath)
	if err != nil {
		if task.onComplete != nil {
			task.onComplete("", 0, fmt.Errorf("create file: %w", err))
		}
		return
	}

	n, err := io.Copy(f, resp.Body)
	f.Close()
	if err != nil {
		os.Remove(localPath)
		if task.onComplete != nil {
			task.onComplete("", 0, fmt.Errorf("write file: %w", err))
		}
		return
	}

	logger.Debug("Media downloaded", "path", localPath, "size", n, "type", task.msgType)
	if task.onComplete != nil {
		task.onComplete(localPath, n, nil)
	}
}

func (md *MediaDownloader) guessExtension(msgType, contentType string) string {
	switch msgType {
	case "image":
		if strings.Contains(contentType, "png") {
			return ".png"
		}
		if strings.Contains(contentType, "gif") {
			return ".gif"
		}
		return ".jpg"
	case "voice":
		return ".mp3"
	case "video":
		return ".mp4"
	}
	if strings.Contains(contentType, "pdf") {
		return ".pdf"
	}
	if strings.Contains(contentType, "zip") {
		return ".zip"
	}
	return ".bin"
}
