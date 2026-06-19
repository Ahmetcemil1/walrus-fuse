use crate::db::MetadataDb;
use crate::walrus::WalrusClient;
use crate::encrypt::Crypter;
use fuser::{
    FileAttr, FileType, Filesystem, ReplyAttr, ReplyCreate, ReplyData, ReplyDirectory, ReplyEmpty,
    ReplyEntry, ReplyWrite, Request,
};
use libc::{EEXIST, EINVAL, EIO, ENOENT};
use log::{debug, error, info};
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

const TTL: Duration = Duration::from_secs(1);

pub struct WalrusFS {
    pub db: MetadataDb,
    pub walrus: WalrusClient,
    pub cache_dir: PathBuf,
    pub rt_handle: tokio::runtime::Handle,
    pub crypter: Option<Arc<Crypter>>,
}

impl WalrusFS {
    pub fn new(
        db: MetadataDb,
        walrus: WalrusClient,
        cache_dir: PathBuf,
        rt_handle: tokio::runtime::Handle,
        crypter: Option<Arc<Crypter>>,
    ) -> Self {
        // Ensure cache directory exists
        std::fs::create_dir_all(&cache_dir).unwrap();
        Self {
            db,
            walrus,
            cache_dir,
            rt_handle,
            crypter,
        }
    }

    fn get_cache_path(&self, inode: u64) -> PathBuf {
        self.cache_dir.join(format!("{}.cache", inode))
    }

    fn convert_to_file_attr(&self, entry: &crate::db::FileEntry) -> FileAttr {
        let file_type = if entry.is_dir {
            FileType::Directory
        } else {
            FileType::RegularFile
        };
        
        let perm = if entry.is_dir { 0o755 } else { 0o644 };

        FileAttr {
            ino: entry.inode,
            size: entry.size,
            blocks: (entry.size + 511) / 512,
            atime: UNIX_EPOCH + Duration::from_secs(entry.modified_at),
            mtime: UNIX_EPOCH + Duration::from_secs(entry.modified_at),
            ctime: UNIX_EPOCH + Duration::from_secs(entry.created_at),
            crtime: UNIX_EPOCH + Duration::from_secs(entry.created_at),
            kind: file_type,
            perm,
            nlink: 1,
            uid: unsafe { libc::getuid() },
            gid: unsafe { libc::getgid() },
            rdev: 0,
            flags: 0,
            blksize: 512,
        }
    }
}

impl Filesystem for WalrusFS {
    fn lookup(&mut self, _req: &Request, parent: u64, name: &OsStr, reply: ReplyEntry) {
        let name_str = match name.to_str() {
            Some(s) => s,
            None => {
                reply.error(EINVAL);
                return;
            }
        };

        debug!("lookup: parent={}, name={}", parent, name_str);

        match self.db.lookup(parent, name_str) {
            Ok(Some(entry)) => {
                let attr = self.convert_to_file_attr(&entry);
                reply.entry(&TTL, &attr, 0);
            }
            Ok(None) => {
                reply.error(ENOENT);
            }
            Err(e) => {
                error!("Database lookup error: {:?}", e);
                reply.error(EIO);
            }
        }
    }

    fn getattr(&mut self, _req: &Request, ino: u64, reply: ReplyAttr) {
        debug!("getattr: ino={}", ino);

        match self.db.get_entry(ino) {
            Ok(Some(entry)) => {
                let attr = self.convert_to_file_attr(&entry);
                reply.attr(&TTL, &attr);
            }
            Ok(None) => {
                reply.error(ENOENT);
            }
            Err(e) => {
                error!("Database get_entry error: {:?}", e);
                reply.error(EIO);
            }
        }
    }

    fn mkdir(
        &mut self,
        _req: &Request,
        parent: u64,
        name: &OsStr,
        _mode: u32,
        _umask: u32,
        reply: ReplyEntry,
    ) {
        let name_str = match name.to_str() {
            Some(s) => s,
            None => {
                reply.error(EINVAL);
                return;
            }
        };

        info!("mkdir: parent={}, name={}", parent, name_str);

        // Check if exists
        match self.db.lookup(parent, name_str) {
            Ok(Some(_)) => {
                reply.error(EEXIST);
                return;
            }
            Err(e) => {
                error!("Database lookup error: {:?}", e);
                reply.error(EIO);
                return;
            }
            _ => {}
        }

        match self.db.create_entry(parent, name_str, true, 0) {
            Ok(entry) => {
                let attr = self.convert_to_file_attr(&entry);
                reply.entry(&TTL, &attr, 0);
            }
            Err(e) => {
                error!("Database create_entry error: {:?}", e);
                reply.error(EIO);
            }
        }
    }

    fn mknod(
        &mut self,
        _req: &Request,
        parent: u64,
        name: &OsStr,
        _mode: u32,
        _umask: u32,
        _rdev: u32,
        reply: ReplyEntry,
    ) {
        let name_str = match name.to_str() {
            Some(s) => s,
            None => {
                reply.error(EINVAL);
                return;
            }
        };

        info!("mknod (create file): parent={}, name={}", parent, name_str);

        match self.db.create_entry(parent, name_str, false, 0) {
            Ok(entry) => {
                let attr = self.convert_to_file_attr(&entry);
                reply.entry(&TTL, &attr, 0);
            }
            Err(e) => {
                error!("Database create_entry error: {:?}", e);
                reply.error(EIO);
            }
        }
    }

    fn create(
        &mut self,
        _req: &Request,
        parent: u64,
        name: &OsStr,
        _mode: u32,
        _umask: u32,
        _flags: i32,
        reply: ReplyCreate,
    ) {
        let name_str = match name.to_str() {
            Some(s) => s,
            None => {
                reply.error(EINVAL);
                return;
            }
        };

        info!("create file: parent={}, name={}", parent, name_str);

        match self.db.create_entry(parent, name_str, false, 0) {
            Ok(entry) => {
                let attr = self.convert_to_file_attr(&entry);
                
                // Create empty cache file
                let cache_path = self.get_cache_path(entry.inode);
                if let Err(e) = File::create(&cache_path) {
                    error!("Failed to create cache file: {:?}", e);
                    reply.error(EIO);
                    return;
                }

                reply.created(&TTL, &attr, 0, 0, 0);
            }
            Err(e) => {
                error!("Database create_entry error: {:?}", e);
                reply.error(EIO);
            }
        }
    }

    fn readdir(
        &mut self,
        _req: &Request,
        ino: u64,
        _fh: u64,
        offset: i64,
        mut reply: ReplyDirectory,
    ) {
        debug!("readdir: ino={}, offset={}", ino, offset);

        if offset < 0 {
            reply.error(EINVAL);
            return;
        }

        let mut entries = vec![
            (ino, FileType::Directory, ".".to_string()),
            (
                match self.db.get_entry(ino) {
                    Ok(Some(entry)) => entry.parent_inode,
                    _ => ino,
                },
                FileType::Directory,
                "..".to_string(),
            ),
        ];

        match self.db.list_dir(ino) {
            Ok(db_entries) => {
                for entry in db_entries {
                    let file_type = if entry.is_dir {
                        FileType::Directory
                    } else {
                        FileType::RegularFile
                    };
                    entries.push((entry.inode, file_type, entry.name));
                }
            }
            Err(e) => {
                error!("Database list_dir error: {:?}", e);
                reply.error(EIO);
                return;
            }
        }

        for (i, entry) in entries.into_iter().enumerate().skip(offset as usize) {
            // idx must be 1-based or 0-based index increments
            let buffer_full = reply.add(entry.0, (i + 1) as i64, entry.1, entry.2);
            if buffer_full {
                break;
            }
        }

        reply.ok();
    }

    fn open(&mut self, _req: &Request, ino: u64, _flags: i32, reply: fuser::ReplyOpen) {
        info!("open: ino={}", ino);

        let entry = match self.db.get_entry(ino) {
            Ok(Some(e)) => e,
            Ok(None) => {
                reply.error(ENOENT);
                return;
            }
            Err(e) => {
                error!("Database error: {:?}", e);
                reply.error(EIO);
                return;
            }
        };

        if entry.is_dir {
            reply.opened(0, 0);
            return;
        }

        let cache_path = self.get_cache_path(ino);

        // If file has a blob_id and is not cached, fetch it from Walrus
        if let Some(blob_id) = &entry.blob_id {
            if !cache_path.exists() {
                info!("Downloading blob_id {} for inode {}", blob_id, ino);
                let rt = self.rt_handle.clone();
                let walrus = &self.walrus;
                let blob_id_clone = blob_id.clone();
                let dl_result = rt.block_on(async move {
                    walrus.download_blob(&blob_id_clone).await
                });

                match dl_result {
                    Ok(data) => {
                        let final_data = if let Some(ref crypter) = self.crypter {
                            info!("Decrypting downloaded data for inode {}", ino);
                            match crypter.decrypt(&data) {
                                Ok(decrypted) => decrypted,
                                Err(e) => {
                                    error!("Decryption failed: {:?}", e);
                                    reply.error(EIO);
                                    return;
                                }
                            }
                        } else {
                            data
                        };

                        if let Err(e) = std::fs::write(&cache_path, final_data) {
                            error!("Failed to write downloaded cache file: {:?}", e);
                            reply.error(EIO);
                            return;
                        }
                    }
                    Err(e) => {
                        error!("Failed to download from Walrus: {:?}", e);
                        reply.error(EIO);
                        return;
                    }
                }
            }
        } else {
            // Empty new file, create empty cache file if it doesn't exist
            if !cache_path.exists() {
                if let Err(e) = File::create(&cache_path) {
                    error!("Failed to create cache file: {:?}", e);
                    reply.error(EIO);
                    return;
                }
            }
        }

        reply.opened(0, 0);
    }

    fn read(
        &mut self,
        _req: &Request,
        ino: u64,
        _fh: u64,
        offset: i64,
        size: u32,
        _flags: i32,
        _lock_owner: Option<u64>,
        reply: ReplyData,
    ) {
        debug!("read: ino={}, offset={}, size={}", ino, offset, size);

        let cache_path = self.get_cache_path(ino);
        if !cache_path.exists() {
            reply.error(ENOENT);
            return;
        }

        let mut file = match File::open(cache_path) {
            Ok(f) => f,
            Err(e) => {
                error!("Failed to open cache file for reading: {:?}", e);
                reply.error(EIO);
                return;
            }
        };

        if let Err(e) = file.seek(SeekFrom::Start(offset as u64)) {
            error!("Seek failed: {:?}", e);
            reply.error(EIO);
            return;
        }

        let mut buf = vec![0; size as usize];
        match file.read(&mut buf) {
            Ok(n) => {
                reply.data(&buf[..n]);
            }
            Err(e) => {
                error!("Read failed: {:?}", e);
                reply.error(EIO);
            }
        }
    }

    fn write(
        &mut self,
        _req: &Request,
        ino: u64,
        _fh: u64,
        offset: i64,
        data: &[u8],
        _write_flags: u32,
        _flags: i32,
        _lock_owner: Option<u64>,
        reply: ReplyWrite,
    ) {
        debug!("write: ino={}, offset={}, size={}", ino, offset, data.len());

        let cache_path = self.get_cache_path(ino);
        let mut file = match OpenOptions::new().write(true).create(true).open(&cache_path) {
            Ok(f) => f,
            Err(e) => {
                error!("Failed to open cache file for writing: {:?}", e);
                reply.error(EIO);
                return;
            }
        };

        if let Err(e) = file.seek(SeekFrom::Start(offset as u64)) {
            error!("Seek failed in write: {:?}", e);
            reply.error(EIO);
            return;
        }

        match file.write_all(data) {
            Ok(_) => {
                // Update size in db
                if let Ok(metadata) = std::fs::metadata(&cache_path) {
                    let _ = self.db.update_size(ino, metadata.len());
                }
                reply.written(data.len() as u32);
            }
            Err(e) => {
                error!("Write failed: {:?}", e);
                reply.error(EIO);
            }
        }
    }

    fn flush(&mut self, _req: &Request, ino: u64, _fh: u64, _lock_owner: u64, reply: ReplyEmpty) {
        info!("flush: queuing upload for ino={}", ino);

        let entry = match self.db.get_entry(ino) {
            Ok(Some(e)) => e,
            _ => {
                reply.error(ENOENT);
                return;
            }
        };

        if entry.is_dir {
            reply.error(EINVAL);
            return;
        }

        // Write-back queue: simply set status as pending_upload so background daemon uploads it
        if let Err(e) = self.db.update_upload_status(ino, "pending_upload") {
            error!("Failed to queue upload in DB: {:?}", e);
            reply.error(EIO);
            return;
        }

        reply.ok();
    }

    fn rmdir(&mut self, _req: &Request, parent: u64, name: &OsStr, reply: ReplyEmpty) {
        let name_str = match name.to_str() {
            Some(s) => s,
            None => {
                reply.error(EINVAL);
                return;
            }
        };

        info!("rmdir: parent={}, name={}", parent, name_str);

        match self.db.lookup(parent, name_str) {
            Ok(Some(entry)) => {
                if !entry.is_dir {
                    reply.error(EINVAL);
                    return;
                }
                // Check if directory is empty
                match self.db.list_dir(entry.inode) {
                    Ok(list) => {
                        if !list.is_empty() {
                            reply.error(libc::ENOTEMPTY);
                            return;
                        }
                    }
                    Err(_) => {
                        reply.error(EIO);
                        return;
                    }
                }

                if self.db.delete_entry(entry.inode).is_ok() {
                    reply.ok();
                } else {
                    reply.error(EIO);
                }
            }
            Ok(None) => {
                reply.error(ENOENT);
            }
            Err(_) => {
                reply.error(EIO);
            }
        }
    }

    fn unlink(&mut self, _req: &Request, parent: u64, name: &OsStr, reply: ReplyEmpty) {
        let name_str = match name.to_str() {
            Some(s) => s,
            None => {
                reply.error(EINVAL);
                return;
            }
        };

        info!("unlink: parent={}, name={}", parent, name_str);

        match self.db.lookup(parent, name_str) {
            Ok(Some(entry)) => {
                if entry.is_dir {
                    reply.error(EINVAL);
                    return;
                }

                // Delete local cache file
                let cache_path = self.get_cache_path(entry.inode);
                if cache_path.exists() {
                    let _ = std::fs::remove_file(cache_path);
                }

                // Delete from DB
                if self.db.delete_entry(entry.inode).is_ok() {
                    reply.ok();
                } else {
                    reply.error(EIO);
                }
            }
            Ok(None) => {
                reply.error(ENOENT);
            }
            Err(_) => {
                reply.error(EIO);
            }
        }
    }
}
