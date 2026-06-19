use tempfile::NamedTempFile;
use walrus_fuse::db::MetadataDb;

#[test]
fn test_database_init() {
    let tmp_file = NamedTempFile::new().unwrap();
    let db = MetadataDb::new(tmp_file.path()).unwrap();

    // Verify root node exists
    let root = db.get_entry(1).unwrap().unwrap();
    assert_eq!(root.inode, 1);
    assert!(root.is_dir);
    assert_eq!(root.name, "");
}

#[test]
fn test_create_and_lookup() {
    let tmp_file = NamedTempFile::new().unwrap();
    let db = MetadataDb::new(tmp_file.path()).unwrap();

    // Create a directory
    let dir = db.create_entry(1, "my_dir", true, 0).unwrap();
    assert_eq!(dir.name, "my_dir");
    assert!(dir.is_dir);

    // Create a file under directory
    let file = db.create_entry(dir.inode, "test.txt", false, 100).unwrap();
    assert_eq!(file.name, "test.txt");
    assert!(!file.is_dir);
    assert_eq!(file.parent_inode, dir.inode);

    // Lookup file
    let found = db.lookup(dir.inode, "test.txt").unwrap().unwrap();
    assert_eq!(found.inode, file.inode);
    assert_eq!(found.size, 100);
}

#[test]
fn test_list_directory() {
    let tmp_file = NamedTempFile::new().unwrap();
    let db = MetadataDb::new(tmp_file.path()).unwrap();

    db.create_entry(1, "file1.txt", false, 10).unwrap();
    db.create_entry(1, "file2.txt", false, 20).unwrap();
    db.create_entry(1, "subdir", true, 0).unwrap();

    let list = db.list_dir(1).unwrap();
    assert_eq!(list.len(), 3);

    let names: Vec<String> = list.into_iter().map(|e| e.name).collect();
    assert!(names.contains(&"file1.txt".to_string()));
    assert!(names.contains(&"file2.txt".to_string()));
    assert!(names.contains(&"subdir".to_string()));
}

#[test]
fn test_update_blob_id() {
    let tmp_file = NamedTempFile::new().unwrap();
    let db = MetadataDb::new(tmp_file.path()).unwrap();

    let file = db.create_entry(1, "data.bin", false, 0).unwrap();
    assert!(file.blob_id.is_none());

    db.update_blob_id(file.inode, "mock-blob-id-123", Some("0xobject"), 1024).unwrap();

    let updated = db.get_entry(file.inode).unwrap().unwrap();
    assert_eq!(updated.blob_id.unwrap(), "mock-blob-id-123");
    assert_eq!(updated.sui_object_id.unwrap(), "0xobject");
    assert_eq!(updated.size, 1024);
}

#[test]
fn test_delete_entry() {
    let tmp_file = NamedTempFile::new().unwrap();
    let db = MetadataDb::new(tmp_file.path()).unwrap();

    let file = db.create_entry(1, "delete_me.txt", false, 0).unwrap();
    assert!(db.get_entry(file.inode).unwrap().is_some());

    db.delete_entry(file.inode).unwrap();
    assert!(db.get_entry(file.inode).unwrap().is_none());
}
