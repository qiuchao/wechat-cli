package storage

import "database/sql"

func InitMainDB(db *sql.DB) error {
	schema := `
	CREATE TABLE IF NOT EXISTS accounts (
		id TEXT PRIMARY KEY,
		name TEXT,
		nickname TEXT,
		wxid TEXT,
		status TEXT DEFAULT 'offline',
		avatar_url TEXT,
		last_login_at TIMESTAMP,
		created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
	);

	CREATE TABLE IF NOT EXISTS settings (
		key TEXT PRIMARY KEY,
		value TEXT
	);

	CREATE TABLE IF NOT EXISTS hot_reload_storage (
		account_id TEXT PRIMARY KEY,
		data BLOB,
		updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
	);
	`
	_, err := db.Exec(schema)
	return err
}

func InitAccountDB(db *sql.DB) error {
	schema := `
	CREATE TABLE IF NOT EXISTS contacts (
		id TEXT PRIMARY KEY,
		username TEXT,
		nickname TEXT,
		remark_name TEXT,
		avatar_url TEXT,
		type TEXT,
		signature TEXT,
		sex INTEGER DEFAULT 0,
		province TEXT,
		city TEXT,
		country TEXT,
		star INTEGER DEFAULT 0,
		updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
	);

	CREATE TABLE IF NOT EXISTS conversations (
		id TEXT PRIMARY KEY,
		display_name TEXT,
		type TEXT,
		last_message TEXT,
		last_message_at TIMESTAMP,
		unread_count INTEGER DEFAULT 0,
		is_pinned INTEGER DEFAULT 0,
		draft TEXT,
		updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
	);

	CREATE TABLE IF NOT EXISTS messages (
		id INTEGER PRIMARY KEY AUTOINCREMENT,
		conversation_id TEXT NOT NULL,
		sender_id TEXT,
		sender_name TEXT,
		msg_type TEXT,
		content TEXT,
		media_url TEXT,
		media_local_path TEXT,
		reply_to_id INTEGER,
		is_from_self INTEGER DEFAULT 0,
		is_revoked INTEGER DEFAULT 0,
		original_content TEXT,
		extra_data TEXT,
		send_status TEXT DEFAULT 'sent',
		created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
	);

	CREATE INDEX IF NOT EXISTS idx_messages_conversation ON messages(conversation_id);
	CREATE INDEX IF NOT EXISTS idx_messages_created_at ON messages(created_at);

	CREATE TABLE IF NOT EXISTS media (
		id INTEGER PRIMARY KEY AUTOINCREMENT,
		message_id INTEGER,
		type TEXT,
		local_path TEXT,
		file_size INTEGER,
		download_status TEXT DEFAULT 'pending',
		created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
	);

	CREATE TABLE IF NOT EXISTS friend_requests (
		id INTEGER PRIMARY KEY AUTOINCREMENT,
		from_id TEXT NOT NULL,
		from_name TEXT,
		from_avatar TEXT,
		hello_msg TEXT,
		status TEXT DEFAULT 'pending',
		created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
	);

	CREATE TABLE IF NOT EXISTS auto_replies (
		id INTEGER PRIMARY KEY AUTOINCREMENT,
		pattern TEXT NOT NULL,
		reply TEXT NOT NULL,
		match_type TEXT DEFAULT 'keyword',
		enabled INTEGER DEFAULT 1,
		created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
	);

	CREATE TABLE IF NOT EXISTS dnd_settings (
		id INTEGER PRIMARY KEY CHECK (id = 1),
		enabled INTEGER DEFAULT 0,
		start_time TEXT DEFAULT '23:00',
		end_time TEXT DEFAULT '07:00'
	);
	INSERT OR IGNORE INTO dnd_settings (id) VALUES (1);

	CREATE TABLE IF NOT EXISTS notification_settings (
		conversation_id TEXT PRIMARY KEY,
		notify_mode TEXT DEFAULT 'default',
		sound_enabled INTEGER DEFAULT 1,
		preview_enabled INTEGER DEFAULT 1
	);
	
	`
	if _, err := db.Exec(schema); err != nil {
		return err
	}

	// 迁移：为旧数据库添加列（忽略列已存在错误）
	_, _ = db.Exec(`ALTER TABLE messages ADD COLUMN original_content TEXT`)
	_, _ = db.Exec(`ALTER TABLE conversations ADD COLUMN is_muted INTEGER DEFAULT 0`)
	_, _ = db.Exec(`ALTER TABLE contacts ADD COLUMN sex INTEGER DEFAULT 0`)
	_, _ = db.Exec(`ALTER TABLE contacts ADD COLUMN province TEXT`)
	_, _ = db.Exec(`ALTER TABLE contacts ADD COLUMN city TEXT`)
	_, _ = db.Exec(`ALTER TABLE contacts ADD COLUMN country TEXT`)
	_, _ = db.Exec(`ALTER TABLE contacts ADD COLUMN star INTEGER DEFAULT 0`)
	_, _ = db.Exec(`ALTER TABLE auto_replies ADD COLUMN reply_type TEXT DEFAULT 'text'`)

	// FTS5 全文搜索（可选，部分 SQLite 构建不含 fts5）
	// 只有 FTS 表创建成功时才创建 trigger，避免触发器在 FTS 表不存在时报错
	ftsOK := false
	if _, err := db.Exec(`CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
		content,
		content='messages',
		content_rowid='id'
	)`); err == nil {
		ftsOK = true
	}
	if ftsOK {
		_, _ = db.Exec(`CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
			INSERT INTO messages_fts(rowid, content) VALUES (new.id, COALESCE(new.content, ''));
		END`)
		_, _ = db.Exec(`CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
			INSERT INTO messages_fts(messages_fts, rowid, content) VALUES('delete', old.id, COALESCE(old.content, ''));
		END`)
		_, _ = db.Exec(`CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE ON messages BEGIN
			INSERT INTO messages_fts(messages_fts, rowid, content) VALUES('delete', old.id, COALESCE(old.content, ''));
			INSERT INTO messages_fts(rowid, content) VALUES (new.id, COALESCE(new.content, ''));
		END`)
	}

	return nil
}
