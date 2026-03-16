package api

import (
	"encoding/json"
	"fmt"
	"net"
	"sync"

	"github.com/qiuchao/wechat-cli/daemon/logger"
)

type Server struct {
	listener net.Listener
	clients  map[*Client]bool
	mu       sync.RWMutex
	handler  *Handler
}

type Client struct {
	conn   net.Conn
	server *Server
	sendCh chan []byte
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

func (s *Server) acceptLoop() {
	for {
		conn, err := s.listener.Accept()
		if err != nil {
			select {
			default:
				logger.Error("Accept error", "err", err)
			}
			return
		}
		client := &Client{
			conn:   conn,
			server: s,
			sendCh: make(chan []byte, 64),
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
	c.conn.Close()
	close(c.sendCh)
	logger.Info("Client disconnected", "remote", c.conn.RemoteAddr().String())
}

func (s *Server) BroadcastEvent(method string, params interface{}) {
	event := NewEvent(method, params)
	frame, err := EncodeFrame(event)
	if err != nil {
		logger.Error("Failed to encode broadcast event", "method", method, "err", err)
		return
	}

	s.mu.RLock()
	defer s.mu.RUnlock()

	for client := range s.clients {
		select {
		case client.sendCh <- frame:
		default:
			logger.Warn("Client send buffer full, dropping event", "remote", client.conn.RemoteAddr().String())
		}
	}
}

func (c *Client) readLoop() {
	defer c.server.removeClient(c)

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
			c.SendResponse(resp)
			continue
		}

		if req.JSONRPC != "2.0" {
			resp := NewErrorResponse(req.ID, -32600, "Invalid Request: jsonrpc must be 2.0")
			c.SendResponse(resp)
			continue
		}

		logger.Debug("RPC request", "method", req.Method, "id", req.ID)
		resp := c.server.handler.HandleRequest(c, &req)
		if resp != nil {
			c.SendResponse(resp)
		}
	}
}

func (c *Client) writeLoop() {
	for frame := range c.sendCh {
		_, err := c.conn.Write(frame)
		if err != nil {
			logger.Debug("Client write error", "remote", c.conn.RemoteAddr().String(), "err", err)
			return
		}
	}
}

func (c *Client) SendResponse(resp *Response) {
	frame, err := EncodeFrame(resp)
	if err != nil {
		logger.Error("Failed to encode response", "err", err)
		return
	}
	select {
	case c.sendCh <- frame:
	default:
		logger.Warn("Client send buffer full, dropping response")
	}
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
	default:
		logger.Warn("Client send buffer full, dropping event")
	}
}
