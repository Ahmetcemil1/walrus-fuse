use walrus_fuse::db::MetadataDb;
use walrus_fuse::fs::WalrusFS;
use walrus_fuse::walrus::WalrusClient;
use walrus_fuse::uploader::BackgroundUploader;
use walrus_fuse::encrypt::Crypter;

use fuser::MountOption;
use std::env;
use std::path::PathBuf;
use std::process;
use std::sync::Arc;

fn print_usage() {
    println!("Usage: walrus-fuse <mount_point> [options]");
    println!("Options:");
    println!("  --db <path>      SQLite metadata database file path (default: ~/.config/walrus/fuse_metadata.db)");
    println!("  --cache <path>   File cache directory (default: ~/.config/walrus/fuse_cache)");
    println!("  --pass <pwd>     Optional password to enable client-side AES encryption");
}

fn main() {
    env_logger::init_from_env(env_logger::Env::default().default_filter_or("info"));

    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        process::exit(1);
    }

    let mount_point = PathBuf::from(&args[1]);

    // Default paths
    let home = env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let mut db_path = PathBuf::from(&home).join(".config/walrus/fuse_metadata.db");
    let mut cache_dir = PathBuf::from(&home).join(".config/walrus/fuse_cache");
    let mut password = None;

    // Manually parse command line arguments for fast compilation without clap
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => {
                if i + 1 < args.len() {
                    db_path = PathBuf::from(&args[i + 1]);
                    i += 2;
                } else {
                    eprintln!("Error: --db option requires a value.");
                    process::exit(1);
                }
            }
            "--cache" => {
                if i + 1 < args.len() {
                    cache_dir = PathBuf::from(&args[i + 1]);
                    i += 2;
                } else {
                    eprintln!("Error: --cache option requires a value.");
                    process::exit(1);
                }
            }
            "--pass" => {
                if i + 1 < args.len() {
                    password = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    eprintln!("Error: --pass option requires a value.");
                    process::exit(1);
                }
            }
            _ => {
                eprintln!("Error: Unknown option '{}'", args[i]);
                print_usage();
                process::exit(1);
            }
        }
    }

    // Ensure directories exist
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::create_dir_all(&cache_dir).unwrap();

    println!("Starting Walrus FUSE Daemon...");
    println!("  Mount Point: {:?}", mount_point);
    println!("  Metadata DB: {:?}", db_path);
    println!("  Cache Dir: {:?}", cache_dir);
    if password.is_some() {
        println!("  AES Encryption: Enabled");
    } else {
        println!("  AES Encryption: Disabled");
    }

    // Initialize Tokio Runtime
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let rt_handle = rt.handle().clone();

    // Initialize Databases and Clients
    let db = match MetadataDb::new(&db_path) {
        Ok(database) => database,
        Err(e) => {
            eprintln!("Error: Failed to open metadata database: {:?}", e);
            process::exit(1);
        }
    };

    let walrus = Arc::new(WalrusClient::new());
    let crypter = password.clone().map(|p| Arc::new(Crypter::from_password(&p)));

    // Start background uploader
    let uploader = BackgroundUploader::new(
        db_path.clone(),
        walrus.clone(),
        cache_dir.clone(),
        password,
    );
    let _rt_guard = rt.enter();
    uploader.start();

    let fs = WalrusFS::new(
        db,
        (*walrus).clone(), // clone client instance for FS thread
        cache_dir,
        rt_handle,
        crypter,
    );

    let options = vec![
        MountOption::AutoUnmount,
        MountOption::AllowOther,
        MountOption::FSName("walrusfs".to_string()),
    ];

    println!("Mounting filesystem. Press Ctrl+C to exit.");

    if let Err(e) = fuser::mount2(fs, &mount_point, &options) {
        eprintln!("Error: Failed to mount FUSE filesystem: {:?}", e);
        process::exit(1);
    }
}

