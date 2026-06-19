use crate::db::MetadataDb;
use crate::encrypt::Crypter;
use crate::walrus::WalrusClient;
use log::{error, info};
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub struct BackgroundUploader {
    db_path: PathBuf,
    walrus: Arc<WalrusClient>,
    cache_dir: PathBuf,
    crypter: Option<Arc<Crypter>>,
}

impl BackgroundUploader {
    pub fn new(
        db_path: PathBuf,
        walrus: Arc<WalrusClient>,
        cache_dir: PathBuf,
        encryption_password: Option<String>,
    ) -> Self {
        let crypter = encryption_password.map(|p| Arc::new(Crypter::from_password(&p)));
        Self {
            db_path,
            walrus,
            cache_dir,
            crypter,
        }
    }

    fn get_cache_path(&self, inode: u64) -> PathBuf {
        self.cache_dir.join(format!("{}.cache", inode))
    }

    pub fn start(self) {
        tokio::spawn(async move {
            info!("Background uploader task started.");
            
            // Open Connection inside thread to ensure it is Send
            let db = match MetadataDb::new(&self.db_path) {
                Ok(conn) => conn,
                Err(e) => {
                    error!("Failed to open DB in uploader task: {:?}", e);
                    return;
                }
            };

            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                
                let pending = match db.get_pending_uploads() {
                    Ok(list) => list,
                    Err(e) => {
                        error!("Failed to retrieve pending uploads from DB: {:?}", e);
                        continue;
                    }
                };

                for entry in pending {
                    info!("Processing background upload for inode {} ({})", entry.inode, entry.name);
                    
                    // Mark as uploading
                    if let Err(e) = db.update_upload_status(entry.inode, "uploading") {
                        error!("Failed to update status to 'uploading': {:?}", e);
                        continue;
                    }

                    let cache_path = self.get_cache_path(entry.inode);
                    if !cache_path.exists() {
                        error!("Cache file missing for pending upload: {:?}", cache_path);
                        let _ = db.update_upload_status(entry.inode, "failed");
                        continue;
                    }

                    // Read local file contents
                    let mut file = match File::open(&cache_path) {
                        Ok(f) => f,
                        Err(e) => {
                            error!("Failed to open cache file: {:?}", e);
                            let _ = db.update_upload_status(entry.inode, "failed");
                            continue;
                        }
                    };

                    let mut data = Vec::new();
                    if let Err(e) = file.read_to_end(&mut data) {
                        error!("Failed to read cache file: {:?}", e);
                        let _ = db.update_upload_status(entry.inode, "failed");
                        continue;
                    }

                    // Encrypt if password is set
                    let payload = if let Some(ref crypter) = self.crypter {
                        info!("Encrypting payload for inode {}", entry.inode);
                        match crypter.encrypt(&data) {
                            Ok(encrypted) => encrypted,
                            Err(e) => {
                                error!("Encryption failed for inode {}: {:?}", entry.inode, e);
                                let _ = db.update_upload_status(entry.inode, "failed");
                                continue;
                            }
                        }
                    } else {
                        data
                    };

                    // Upload payload to Walrus
                    info!("Uploading payload of size {} bytes to Walrus", payload.len());
                    match self.walrus.upload_blob(payload, 2).await {
                        Ok((blob_id, obj_id)) => {
                            info!("Successfully uploaded inode {} -> Blob ID: {}", entry.inode, blob_id);
                            let file_size = std::fs::metadata(&cache_path).map(|m| m.len()).unwrap_or(0);
                            if let Err(e) = db.update_blob_id(entry.inode, &blob_id, obj_id.as_deref(), file_size) {
                                error!("Failed to write updated blob ID to DB: {:?}", e);
                            }
                        }
                        Err(e) => {
                            error!("Walrus upload failed for inode {}: {:?}", entry.inode, e);
                            let _ = db.update_upload_status(entry.inode, "failed");
                        }
                    }
                }
            }
        });
    }
}
