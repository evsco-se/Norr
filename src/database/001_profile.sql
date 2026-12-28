-- Settings are keyed independently. Folder order follows the first bookmark,
-- just as it did in settings.json. A NULL folder is the top level.
CREATE TABLE preferences (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE folders (
    id INTEGER PRIMARY KEY,
    name TEXT UNIQUE NOT NULL
);
CREATE TABLE bookmarks (
    position INTEGER PRIMARY KEY,
    url TEXT UNIQUE NOT NULL,
    title TEXT NOT NULL,
    folder_id INTEGER REFERENCES folders(id)
);
CREATE INDEX bookmarks_by_folder ON bookmarks(folder_id, position);

-- DPAPI protects page titles, paths and visited addresses. An immutable
-- visit id lets the worker reuse already decrypted records across commits.
CREATE TABLE history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    visited INTEGER NOT NULL,
    payload BLOB NOT NULL
);
CREATE INDEX history_by_time ON history(visited DESC);

-- Keep the active index and ordered list in one atomic, encrypted snapshot.
-- Opening a large saved session then needs only one Windows DPAPI call.
CREATE TABLE session (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    payload BLOB NOT NULL
);
CREATE TABLE downloads (
    id INTEGER PRIMARY KEY,
    started INTEGER NOT NULL,
    payload BLOB NOT NULL
);
CREATE INDEX downloads_by_time ON downloads(started DESC, id DESC);
