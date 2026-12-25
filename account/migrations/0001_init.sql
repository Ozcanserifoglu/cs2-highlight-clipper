CREATE TABLE users (
  id TEXT PRIMARY KEY,
  email TEXT NOT NULL UNIQUE,
  created_at INTEGER NOT NULL,
  -- When the player agreed to news by e-mail, and to which text. NULL: no news.
  news_at INTEGER,
  news_text TEXT
);

CREATE TABLE codes (
  id INTEGER PRIMARY KEY,
  email TEXT NOT NULL,
  code_hash TEXT NOT NULL,
  sent_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  tries INTEGER NOT NULL DEFAULT 0,
  used INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX codes_email ON codes (email, sent_at);

-- One row for every code sent in the last day, to limit how many one network
-- gets. The address of the network is only here as a keyed hash.
CREATE TABLE sends (
  id INTEGER PRIMARY KEY,
  network_hash TEXT NOT NULL,
  sent_at INTEGER NOT NULL
);
CREATE INDEX sends_network ON sends (network_hash);

CREATE TABLE sessions (
  token_hash TEXT PRIMARY KEY,
  user_id TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  used_at INTEGER NOT NULL
);
CREATE INDEX sessions_user ON sessions (user_id);

CREATE TABLE settings (
  user_id TEXT PRIMARY KEY,
  revision INTEGER NOT NULL,
  data TEXT NOT NULL,
  updated_at INTEGER NOT NULL
);
