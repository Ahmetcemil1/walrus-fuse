use rusqlite::{params, Connection, Result};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub inode: u64,
    pub parent_inode: u64,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub blob_id: Option<String>,
    pub sui_object_id: Option<String>,
    pub created_at: u64,
    pub modified_at: u64,
    pub upload_status: String, // 'clean', 'pending_upload', 'uploading', 'failed'
}

pub struct MetadataDb {
    conn: Connection,
}

impl MetadataDb {
    pub fn new<P: AsRef<Path>>(path: P) -> Result<Self> {
        let conn = Connection::open(path)?;
        
        // Create table with upload_status
        conn.execute(
            "CREATE TABLE IF NOT EXISTS entries (
                inode INTEGER PRIMARY KEY AUTOINCREMENT,
                parent_inode INTEGER NOT NULL,
                name TEXT NOT NULL,
                is_dir BOOLEAN NOT NULL,
                size INTEGER NOT NULL DEFAULT 0,
                blob_id TEXT,
                sui_object_id TEXT,
                created_at INTEGER NOT NULL,
                modified_at INTEGER NOT NULL,
                upload_status TEXT NOT NULL DEFAULT 'clean',
                UNIQUE(parent_inode, name)
            )",
            [],
        )?;

        // Migration check: if upload_status column does not exist, add it
        {
            let mut check_stmt = conn.prepare("PRAGMA table_info(entries)")?;
            let mut rows = check_stmt.query([])?;
            let mut has_status = false;
            while let Some(row) = rows.next()? {
                let col_name: String = row.get(1)?;
                if col_name == "upload_status" {
                    has_status = true;
                    break;
                }
            }
            if !has_status {
                let _ = conn.execute("ALTER TABLE entries ADD COLUMN upload_status TEXT NOT NULL DEFAULT 'clean'", []);
            }
        }

        // Add root directory (inode 1)
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
            
        conn.execute(
            "INSERT OR IGNORE INTO entries (inode, parent_inode, name, is_dir, size, created_at, modified_at, upload_status)
             VALUES (1, 1, '', 1, 0, ?, ?, 'clean')",
            params![now, now],
        )?;

        Ok(Self { conn })
    }

    pub fn get_entry(&self, inode: u64) -> Result<Option<FileEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT inode, parent_inode, name, is_dir, size, blob_id, sui_object_id, created_at, modified_at, upload_status 
             FROM entries WHERE inode = ?",
        )?;
        
        let mut rows = stmt.query(params![inode])?;
        if let Some(row) = rows.next()? {
            Ok(Some(FileEntry {
                inode: row.get::<_, i64>(0)? as u64,
                parent_inode: row.get::<_, i64>(1)? as u64,
                name: row.get(2)?,
                is_dir: row.get(3)?,
                size: row.get::<_, i64>(4)? as u64,
                blob_id: row.get(5)?,
                sui_object_id: row.get(6)?,
                created_at: row.get::<_, i64>(7)? as u64,
                modified_at: row.get::<_, i64>(8)? as u64,
                upload_status: row.get(9)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn lookup(&self, parent_inode: u64, name: &str) -> Result<Option<FileEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT inode, parent_inode, name, is_dir, size, blob_id, sui_object_id, created_at, modified_at, upload_status 
             FROM entries WHERE parent_inode = ? AND name = ?",
        )?;
        
        let mut rows = stmt.query(params![parent_inode as i64, name])?;
        if let Some(row) = rows.next()? {
            Ok(Some(FileEntry {
                inode: row.get::<_, i64>(0)? as u64,
                parent_inode: row.get::<_, i64>(1)? as u64,
                name: row.get(2)?,
                is_dir: row.get(3)?,
                size: row.get::<_, i64>(4)? as u64,
                blob_id: row.get(5)?,
                sui_object_id: row.get(6)?,
                created_at: row.get::<_, i64>(7)? as u64,
                modified_at: row.get::<_, i64>(8)? as u64,
                upload_status: row.get(9)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn list_dir(&self, parent_inode: u64) -> Result<Vec<FileEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT inode, parent_inode, name, is_dir, size, blob_id, sui_object_id, created_at, modified_at, upload_status 
             FROM entries WHERE parent_inode = ? AND inode != 1",
        )?;
        
        let rows = stmt.query_map(params![parent_inode as i64], |row| {
            Ok(FileEntry {
                inode: row.get::<_, i64>(0)? as u64,
                parent_inode: row.get::<_, i64>(1)? as u64,
                name: row.get(2)?,
                is_dir: row.get(3)?,
                size: row.get::<_, i64>(4)? as u64,
                blob_id: row.get(5)?,
                sui_object_id: row.get(6)?,
                created_at: row.get::<_, i64>(7)? as u64,
                modified_at: row.get::<_, i64>(8)? as u64,
                upload_status: row.get(9)?,
            })
        })?;

        let mut entries = Vec::new();
        for r in rows {
            entries.push(r?);
        }
        Ok(entries)
    }

    pub fn create_entry(
        &self,
        parent_inode: u64,
        name: &str,
        is_dir: bool,
        size: u64,
    ) -> Result<FileEntry> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        self.conn.execute(
            "INSERT INTO entries (parent_inode, name, is_dir, size, created_at, modified_at, upload_status)
             VALUES (?, ?, ?, ?, ?, ?, 'clean')",
            params![parent_inode as i64, name, is_dir, size as i64, now as i64, now as i64],
        )?;

        let inode = self.conn.last_insert_rowid() as u64;

        Ok(FileEntry {
            inode,
            parent_inode,
            name: name.to_string(),
            is_dir,
            size,
            blob_id: None,
            sui_object_id: None,
            created_at: now,
            modified_at: now,
            upload_status: "clean".to_string(),
        })
    }

    pub fn update_blob_id(&self, inode: u64, blob_id: &str, sui_object_id: Option<&str>, size: u64) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        self.conn.execute(
            "UPDATE entries SET blob_id = ?, sui_object_id = ?, size = ?, modified_at = ?, upload_status = 'clean' WHERE inode = ?",
            params![blob_id, sui_object_id, size as i64, now as i64, inode as i64],
        )?;
        Ok(())
    }

    pub fn update_size(&self, inode: u64, size: u64) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        self.conn.execute(
            "UPDATE entries SET size = ?, modified_at = ? WHERE inode = ?",
            params![size as i64, now as i64, inode as i64],
        )?;
        Ok(())
    }

    pub fn update_upload_status(&self, inode: u64, status: &str) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        self.conn.execute(
            "UPDATE entries SET upload_status = ?, modified_at = ? WHERE inode = ?",
            params![status, now as i64, inode as i64],
        )?;
        Ok(())
    }

    pub fn get_pending_uploads(&self) -> Result<Vec<FileEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT inode, parent_inode, name, is_dir, size, blob_id, sui_object_id, created_at, modified_at, upload_status 
             FROM entries WHERE is_dir = 0 AND upload_status = 'pending_upload'",
        )?;
        
        let rows = stmt.query_map([], |row| {
            Ok(FileEntry {
                inode: row.get::<_, i64>(0)? as u64,
                parent_inode: row.get::<_, i64>(1)? as u64,
                name: row.get(2)?,
                is_dir: row.get(3)?,
                size: row.get::<_, i64>(4)? as u64,
                blob_id: row.get(5)?,
                sui_object_id: row.get(6)?,
                created_at: row.get::<_, i64>(7)? as u64,
                modified_at: row.get::<_, i64>(8)? as u64,
                upload_status: row.get(9)?,
            })
        })?;

        let mut entries = Vec::new();
        for r in rows {
            entries.push(r?);
        }
        Ok(entries)
    }

    pub fn delete_entry(&self, inode: u64) -> Result<()> {
        self.conn.execute("DELETE FROM entries WHERE inode = ?", params![inode as i64])?;
        Ok(())
    }
}
