PRAGMA journal_mode = WAL;
BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS folders (
    id INTEGER PRIMARY KEY,
    parent_id INTEGER REFERENCES folders(id),
    path TEXT NOT NULL UNIQUE,
    online INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS folders_parent ON folders(parent_id);
CREATE TABLE IF NOT EXISTS photos (
    id INTEGER PRIMARY KEY,
    folder_id INTEGER NOT NULL REFERENCES folders(id),
    stem TEXT NOT NULL,
    confirmed_empty INTEGER NOT NULL DEFAULT 0,
    note TEXT NOT NULL DEFAULT '',
    UNIQUE(folder_id, stem)
);
CREATE TABLE IF NOT EXISTS photo_files (
    id INTEGER PRIMARY KEY,
    photo_id INTEGER NOT NULL REFERENCES photos(id),
    path TEXT NOT NULL UNIQUE,
    format TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    modified_ns INTEGER NOT NULL,
    issue TEXT
);
CREATE INDEX IF NOT EXISTS versions ON photo_files(photo_id);
CREATE TABLE IF NOT EXISTS photo_species (
    photo_id INTEGER NOT NULL REFERENCES photos(id),
    species_id TEXT NOT NULL,
    featured INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(photo_id, species_id)
);
CREATE TABLE IF NOT EXISTS species_covers (
    species_id TEXT PRIMARY KEY,
    photo_id INTEGER NOT NULL,
    FOREIGN KEY(photo_id, species_id) REFERENCES photo_species(photo_id, species_id)
);
CREATE INDEX IF NOT EXISTS by_species ON photo_species(species_id, photo_id);
-- Preserve the display names even when the public catalogue is unavailable.
CREATE TABLE IF NOT EXISTS species_names (
    species_id TEXT PRIMARY KEY,
    zh TEXT NOT NULL,
    english TEXT NOT NULL,
    scientific TEXT NOT NULL,
    release TEXT NOT NULL,
    last_used INTEGER NOT NULL
);
-- Only associations inserted by the latest addition can be removed by undo.
CREATE TABLE IF NOT EXISTS last_additions (
    photo_id INTEGER NOT NULL,
    species_id TEXT NOT NULL,
    was_empty INTEGER NOT NULL,
    PRIMARY KEY(photo_id, species_id),
    FOREIGN KEY(photo_id,species_id) REFERENCES photo_species(photo_id,species_id) ON DELETE CASCADE
);
-- Private settings refer only to immutable copies in the managed catalogue directory.
CREATE TABLE IF NOT EXISTS catalogue_slots (
    slot TEXT PRIMARY KEY CHECK(slot IN ('active','previous')),
    digest TEXT NOT NULL,
    release TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS former_terms (
    term TEXT NOT NULL,
    species_id TEXT NOT NULL,
    PRIMARY KEY(term,species_id)
);
CREATE TABLE IF NOT EXISTS unmatched (
    species_id TEXT PRIMARY KEY
);
PRAGMA user_version = 3;
COMMIT;
