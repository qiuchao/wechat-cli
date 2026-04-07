package wechat

import (
	"bytes"
	"io"
	"net/http"
	"strings"
	"unicode/utf8"

	"os"

	"github.com/qiuchao/wechat-cli/daemon/logger"
)

// utf8SanitizingTransport wraps an http.RoundTripper and strips invalid UTF-8
// bytes from XML response bodies. This fixes openwechat's login XML parse
// failure ("XML syntax error on line 8: invalid UTF-8") that occurs in
// non-Desktop (Web) mode.
type utf8SanitizingTransport struct {
	wrapped http.RoundTripper
}

func (t *utf8SanitizingTransport) RoundTrip(req *http.Request) (*http.Response, error) {
	resp, err := t.wrapped.RoundTrip(req)
	if err != nil || resp == nil || resp.Body == nil {
		return resp, err
	}

	ct := resp.Header.Get("Content-Type")
	isXML := strings.Contains(ct, "xml") || strings.Contains(ct, "text/plain")
	isLoginInfo := strings.Contains(req.URL.Path, "webwxnewloginpage")

	if !isXML && !isLoginInfo {
		return resp, nil
	}

	body, readErr := io.ReadAll(resp.Body)
	resp.Body.Close()
	if readErr != nil {
		return resp, readErr
	}

	if isLoginInfo {
		logger.Info("[Transport] login response captured",
			"url", req.URL.String(),
			"status", resp.StatusCode,
			"contentType", ct,
			"bodyLen", len(body))
		_ = os.WriteFile("/tmp/wechat-login-response.html", body, 0644)
	}

	if !utf8.Valid(body) {
		body = sanitizeUTF8(body)
	}

	resp.Body = io.NopCloser(bytes.NewReader(body))
	resp.ContentLength = int64(len(body))
	return resp, nil
}

func sanitizeUTF8(data []byte) []byte {
	var buf bytes.Buffer
	buf.Grow(len(data))
	for len(data) > 0 {
		r, size := utf8.DecodeRune(data)
		if r == utf8.RuneError && size == 1 {
			buf.WriteByte('?')
			data = data[1:]
		} else {
			buf.Write(data[:size])
			data = data[size:]
		}
	}
	return buf.Bytes()
}
