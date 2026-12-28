-- Shared by the profile's windows. Never populated from private tabs.
CREATE TABLE recently_closed (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    payload BLOB NOT NULL
);
