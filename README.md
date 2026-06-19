# Walrus FUSE Daemon (`walrus-fuse`)

A professional, high-performance POSIX FUSE mounting layer for the **Walrus** decentralized storage protocol. This tool allows you to mount Walrus storage buckets as a local directory on your machine, enabling any Web2 application, script, or database to read and write to Walrus without code modifications.

---

## Key Features

*   **POSIX File System Compliance:** Mount Walrus storage as a native directory. Supports directory creation (`mkdir`), file creation (`touch`, `create`), reading, writing, and listing files.
*   **Asynchronous Write-Back Cache (Queue):** Writes are instantly saved to a high-speed local cache directory and registered in an embedded SQLite database. A background worker daemon uploads the files to Walrus asynchronously, preventing file-system write blocks.
*   **Client-Side AES-256-GCM Encryption:** Optionally secure your files locally before they leave your machine. When mounted with a password, all files are encrypted before uploading to Walrus nodes and transparently decrypted during reads.
*   **Fault-Tolerant Upload Recovery:** If network connectivity drops or the machine is powered off, the daemon tracks pending uploads in SQLite and automatically resumes them when the service starts again.
*   **High Performance:** Employs an embedded SQLite database to map directory structures and resolve metadata queries instantly without network roundtrips.

---

## Architecture Overview

```
                          [ Local Machine (POSIX OS Layer) ]
                                          |
                      +-------------------+-------------------+
                      |                                       |
                      v                                       v
               [ FUSE Driver ]                         [ Cache Dir ]
              (fuser / fs.rs)                         (Local Files)
                      |                                       |
                      +-------------------+-------------------+
                                          |
                                          v
                                   [ SQLite DB ]
                               (Local Metadata)
                                          |
                                          v
                            [ Background Uploader ]
                               (uploader.rs)
                                          |
                                          v  (AES-256-GCM Encrypted)
                            =============================
                             W A L R U S   N E T W O R K
                            =============================
```

---

## Installation

### Prerequisites

1.  **Rust & Cargo:** Make sure you have the Rust toolchain installed (stable).
2.  **FUSE Development Libraries:**
    *   **Ubuntu/Debian:** `sudo apt-get install libfuse-dev`
    *   **macOS:** Install [macFUSE](https://osxfuse.github.io/)

### Build from Source

Clone the repository and compile using Cargo:

```bash
git clone https://github.com/Ahmetcemil1/walrus-fuse.git
cd walrus-fuse
cargo build --release
```

The compiled binary will be available at `target/release/walrus-fuse`.

---

## Usage

### Basic Mount (Unencrypted)

To mount Walrus storage to a local path (e.g., `/mnt/walrus`):

```bash
# Create mount directory
mkdir -p ~/walrus-mount

# Start the daemon
./target/release/walrus-fuse ~/walrus-mount
```

### Encrypted Mount (Client-Side AES)

Provide a password to enable client-side encryption:

```bash
./target/release/walrus-fuse ~/walrus-mount --pass "your-secure-password"
```

### Custom DB and Cache Paths

Specify custom directories for the local cache and SQLite metadata database:

```bash
./target/release/walrus-fuse ~/walrus-mount \
  --db ~/my-walrus-data/metadata.db \
  --cache ~/my-walrus-data/cache
```

### Exit and Unmount

To stop the daemon, press `Ctrl+C`. You can also unmount the directory manually if needed:

```bash
fusermount -u ~/walrus-mount
```

---

## Testing

Run the integration test suite to verify SQLite metadata operations:

```bash
cargo test
```

---

## License

This project is licensed under the MIT License.
