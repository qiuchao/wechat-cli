package api

import (
	"encoding/json"
	"fmt"
	"net"
	"sync"
	"time"

	"github.com/qiuchao/wechat-cli/daemon/logger"
)

type Server struct {
	listener net.Listener
	clients  map[*Client]bool
	mu       sync.RWMutex
	handler  *Handler
}

type Client struct {
	conn     net.Conn
	server   *Server
	sendCh   chan []byte
	closeOnce sync.Once
	done     chan struct{}
}

func NewServer(handler *Handler) *Server {
	return &Server{
		clients: make(map[*Client]bool),
		handler: handler,
	}
}

func (s *Server) Start(host string, port int) error {
	addr := fmt.Sprintf("%s:%d", host, port)
	ln, err := net.Listen("tcp", addr)
	if err != nil {
		return fmt.Errorf("listen on %s: %w", addr, err)
	}
	s.listener = ln
	logger.Info("API server listening", "addr", addr)

	go s.acceptLoop()
	return nil
}

func (s *Server) Stop() {
	logger.Info("[Server] stopping...")
	if s.listener != nil {
		s.listener.Close()
	}
	s.mu.Lock()
	clientCount := len(s.clients)
	for client := range s.clients {
		client.close()
	}
	s.mu.Unlock()
	logger.Info("[Server] stopped", "disconnectedClients", clientCount)
}

func (s *Server) acceptLoop() {
	defer func() {
		if r := recover(); r != nil {
			logger.Error("[acceptLoop] panic recovered", "panic", r)
		}
	}()
	for {
		conn, err := s.listener.Accept()
		if err != nil {
			if ne, ok := err.(net.Error); ok && ne.Timeout() {
				time.Sleep(50 * time.Millisecond)
				continue
			}
			logger.Info("Accept loop ended", "err", err)
			return
		}
		client := &Client{
			conn:   conn,
			server: s,
			sendCh: make(chan []byte, 64),
			done:   make(chan struct{}),
		}
		s.mu.Lock()
		s.clients[client] = true
		s.mu.Unlock()

		logger.Info("Client connected", "remote", conn.RemoteAddr().String())

		go client.readLoop()
		go client.writeLoop()
	}
}

func (s *Server) removeClient(c *Client) {
	s.mu.Lock()
	delete(s.clients, c)
	s.mu.Unlock()
	c.close()
}

func (c *Client) close() {
	c.closeOnce.Do(func() {
		c.conn.Close()
		close(c.sendCh)
		close(c.done)
		logger.Info("Client disconnected", "remote", c.conn.RemoteAddr().String())
	})
}

func (s *Server) BroadcastEvent(method string, params interface{}) {
	event := NewEvent(method, params)
	frame, err := EncodeFrame(event)
	if err != nil {
		logger.Error("[Broadcast] failed to encode event", "method", method, "err", err)
		return
	}

	s.mu.RLock()
	clientCount := len(s.clients)
	s.mu.RUnlock()

	logger.Info("[Broadcast] sending event", "method", method, "clients", clientCount)

	s.mu.RLock()
	defer s.mu.RUnlock()

	sent := 0
	for client := range s.clients {
		select {
		case client.sendCh <- frame:
			sent++
		case <-client.done:
			logger.Debug("[Broadcast] client already closed, skipping", "remote", client.conn.RemoteAddr().String())
		default:
			logger.Warn("[Broadcast] client send buffer full, dropping", "method", method, "remote", client.conn.RemoteAddr().String())
		}
	}
	if clientCount > 0 {
		logger.Debug("[Broadcast] event sent", "method", method, "delivered", sent, "total", clientCount)
	}
}

func (c *Client) readLoop() {
	defer c.server.removeClient(c)
	defer func() {
		if r := recover(); r != nil {
			logger.Error("[readLoop] panic recovered", "remote", c.conn.RemoteAddr().String(), "panic", r)
		}
	}()

	for {
		payload, err := DecodeFrame(c.conn)
		if err != nil {
			logger.Debug("Client read error", "remote", c.conn.RemoteAddr().String(), "err", err)
			return
		}

		var req Request
		if err := json.Unmarshal(payload, &req); err != nil {
			logger.Warn("Invalid JSON-RPC request", "err", err)
			resp := NewErrorResponse(0, -32700, "Parse error")
			c.sendResponse(resp)
			continue
		}

		if req.JSONRPC != "2.0" {
			resp := NewErrorResponse(req.ID, -32600, "Invalid Request: jsonrpc must be 2.0")
			c.sendResponse(resp)
			continue
		}

		logger.Debug("RPC request", "method", req.Method, "id", req.ID)
		resp := c.server.handler.HandleRequest(c, &req)
		if resp != nil {
			c.sendResponse(resp)
		}
	}
}

func (c *Client) writeLoop() {
	defer func() {
		if r := recover(); r != nil {
			logger.Error("[writeLoop] panic recovered", "remote", c.conn.RemoteAddr().String(), "panic", r)
		}
	}()
	for frame := range c.sendCh {
		_, err := c.conn.Write(frame)
		if err != nil {
			logger.Debug("Client write error", "remote", c.conn.RemoteAddr().String(), "err", err)
			c.conn.Close()
			return
		}
	}
}

func (c *Client) sendResponse(resp *Response) {
	frame, err := EncodeFrame(resp)
	if err != nil {
		logger.Error("Failed to encode response", "err", err)
		return
	}
	select {
	case c.sendCh <- frame:
	case <-c.done:
	}
}

func (c *Client) SendResponse(resp *Response) {
	c.sendResponse(resp)
}

func (c *Client) SendEvent(method string, params interface{}) {
	event := NewEvent(method, params)
	frame, err := EncodeFrame(event)
	if err != nil {
		logger.Error("Failed to encode event", "method", method, "err", err)
		return
	}
	select {
	case c.sendCh <- frame:
	case <-c.done:
	}
}
